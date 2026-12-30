"""What both of our Harbor agents need to hide of Podman."""

import os
import re

# Otherwise Podman adds a notice with a path on this computer to every command's output.
os.environ.setdefault("PODMAN_COMPOSE_WARNING_LOGS", "false")


def without_podman_error(text):
    """Podman ends a failed command's output with its own call, which has paths on this computer."""
    return re.sub(r"\n?Error: executing \S*docker-compose .*\Z", "", text or "", flags=re.S)
