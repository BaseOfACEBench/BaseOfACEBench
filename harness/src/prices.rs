//! Finds a model's prices in AWS's price list. Its entries name models and kinds of tokens in several
//! ways, so anything that isn't clear is an error, and never a guess.

use anyhow::{Result, bail};
use serde_json::Value;

use crate::bedrock::Prices;

/// The price list has Bedrock's models in these.
pub const SERVICES: [&str; 3] = ["AmazonBedrockFoundationModels", "AmazonBedrock", "AmazonBedrockService"];

/// `id` is the model's ID without `global.` or `us.`. `name` and `maker` are what Bedrock calls it.
pub fn find(products: &[Value], id: &str, name: &str, maker: &str, global: bool) -> Result<Prices> {
    let mut found: [Option<f64>; 4] = [None; 4];
    let names = [plain(name), plain(&format!("{maker}{name}"))];
    for product in products {
        let attributes = &product["product"]["attributes"];
        let text = |key: &str| attributes[key].as_str().unwrap_or("");
        let usage = text("usagetype").trim_end_matches("-Units").replace('_', "-");
        let by_name = [text("model"), text("servicename")].iter()
            .any(|n| names.contains(&plain(n.trim_end_matches(" (Amazon Bedrock Edition)"))));
        if !by_name && !usage.contains(&format!("-{id}-")) {
            continue;
        }
        let Some((kind, all_regions)) = kind(&usage) else { continue };
        if all_regions != global {
            continue;
        }
        let dimensions = product["terms"]["OnDemand"].as_object().into_iter().flat_map(|o| o.values())
            .filter_map(|o| o["priceDimensions"].as_object()).flat_map(|d| d.values());
        for dimension in dimensions {
            let per = match dimension["unit"].as_str().unwrap_or("") {
                "1K tokens" => 1000.0,
                "1M tokens" => 1.0,
                unit => bail!("{usage} has the unknown unit {unit:?}"),
            };
            let Some(price) = dimension["pricePerUnit"]["USD"].as_str().and_then(|p| p.parse::<f64>().ok()) else {
                bail!("{usage} has no price in dollars");
            };
            let price = (price * per * 1e6).round() / 1e6;
            match found[kind] {
                Some(other) if other != price => bail!("{usage} costs ${price}, but another entry says ${other}"),
                _ => found[kind] = Some(price),
            }
        }
    }
    let (Some(input), Some(output)) = (found[0], found[3]) else {
        bail!("AWS's price list has no clear entry for {name:?}{}", if global { " used globally" } else { "" });
    };
    // A model without these has no cache.
    Ok([input, found[1].unwrap_or(input), found[2].unwrap_or(input), output])
}

fn plain(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric() || *c == '.').collect::<String>().to_lowercase()
}

/// The place in `Prices`, and whether it is for requests that any region may answer. `None` for what we
/// don't use, such as batches, other speeds, long prompts and long caching.
fn kind(usage: &str) -> Option<(usize, bool)> {
    let kinds = [("cache-read-tokens", 1), ("cache-write-tokens", 2), ("output-tokens", 3), ("input-tokens", 0)];
    let (rest, kind) = kinds.iter().find_map(|(name, kind)| Some((usage.split_once(name)?.1, *kind)))?;
    let rest = rest.trim_end_matches("-standard");
    let rest = if kind == 2 { rest.strip_prefix("-30m").unwrap_or(rest) } else { rest };
    match rest {
        "" => Some((kind, false)),
        "-global" => Some((kind, true)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(attributes: Value, price: &str, unit: &str) -> Value {
        json!({"product": {"attributes": attributes},
            "terms": {"OnDemand": {"x": {"priceDimensions": {"y": {"unit": unit, "pricePerUnit": {"USD": price}}}}}}})
    }

    /// Entries as AWS had them in December 2026.
    fn list() -> Vec<Value> {
        let mut list = vec![];
        for (usage, price) in [("input_tokens_global_standard", "4"), ("input_tokens_standard", "4.4"),
            ("input_tokens_global_batch", "2"), ("output_tokens_global_standard", "20"), ("output_tokens_standard", "22"),
            ("cache_read_tokens_global_standard", "0.2"), ("cache_write_tokens_global_standard", "5"),
            ("cache_write_tokens_1h_global_standard", "8"), ("input_tokens_long_ctx_global_standard", "16")] {
            list.push(entry(json!({"model": "Claude Opus 5.6", "usagetype": format!("USW2-MP:USW2_{usage}-Units")}), price, "1M tokens"));
        }
        for (usage, price) in [("mantle-input-tokens-global-standard", "0.0010000000"), ("mantle-output-tokens-global-standard", "0.0030000000"),
            ("mantle-cache-read-tokens-global-standard", "0.0000300000"), ("mantle-cache-write-tokens-30m-global-standard", "0.0012500000"),
            ("mantle-output-tokens-global-flex", "0.0030000000")] {
            list.push(entry(json!({"model": "Amazon Ergo 1.0", "usagetype": format!("USW2-amazon.ergo-1.0-{usage}")}), price, "1K tokens"));
        }
        for (usage, price) in [("glm5-input-tokens", "0.001"), ("glm5-mantle-input-tokens-standard", "0.001"), ("glm5-output-tokens", "0.0032")] {
            list.push(entry(json!({"model": "GLM 5", "usagetype": format!("USW2-zai.{usage}")}), price, "1K tokens"));
        }
        for (usage, price) in [("input", "0.0014"), ("output", "0.0044")] {
            list.push(entry(json!({"servicename": "Amazon Bedrock Service",
                "usagetype": format!("USE1-zai.glm-5.4-mantle-{usage}-tokens-global-standard")}), price, "1K tokens"));
        }
        list
    }

    #[test]
    fn finds_prices_by_name_or_id() {
        let list = list();
        let find = |id, name, maker, global| find(&list, id, name, maker, global);
        assert_eq!(find("anthropic.claude-opus-5-6", "Claude Opus 5.6", "Anthropic", true).unwrap(), [4.0, 0.2, 5.0, 20.0]);
        assert_eq!(find("anthropic.claude-opus-5-6", "Claude Opus 5.6", "Anthropic", false).unwrap(), [4.4, 4.4, 4.4, 22.0]);
        assert_eq!(find("amazon.ergo-1.0", "Ergo 1.0", "Amazon", true).unwrap(), [1.0, 0.03, 1.25, 3.0]);
        assert_eq!(find("zai.glm-5", "GLM 5", "Z.AI", false).unwrap(), [1.0, 1.0, 1.0, 3.2]);
        assert_eq!(find("zai.glm-5.4", "GLM 5.4", "Z.AI", true).unwrap(), [1.4, 1.4, 1.4, 4.4]);
    }

    #[test]
    fn does_not_guess() {
        let mut list = list();
        let error = |list: &[Value], id, name, global| find(list, id, name, "X", global).unwrap_err().to_string();
        assert!(error(&list, "moonshotai.kimi-k3.1", "Kimi K3.1", true).contains("no clear entry"));
        assert!(error(&list, "zai.glm-5", "GLM 5", true).contains("used globally"));
        list.push(entry(json!({"model": "GLM 5", "usagetype": "USW2-zai.glm5-input-tokens"}), "0.002", "1K tokens"));
        assert!(error(&list, "zai.glm-5", "GLM 5", false).contains("another entry says"));
    }
}
