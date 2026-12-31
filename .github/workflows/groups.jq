# From the names of all checks: [{group, checks}], with one group per console. $fast has the ones to leave out.
map(select(IN(($fast / " ")[]) | not))
| (map(select(endswith("-overrun")) | rtrimstr("-overrun"))) as $consoles
| group_by(. as $name | first($consoles[] | select(. as $c | $name | startswith($c + "-"))) // "others")
| map({group: (.[0] as $name | first($consoles[] | select(. as $c | $name | startswith($c + "-"))) // "others"), checks: join(" ")})
