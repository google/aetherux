# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

# The Aether MCP server, from a published GitHub Release. The release workflow
# (.github/workflows/release.yml) builds this for linux/amd64 and linux/arm64
# with AETHER_VERSION set to the release being published.
FROM ubuntu:24.04
ARG AETHER_VERSION=1.0.0
ARG TARGETARCH
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl python3 tar && rm -rf /var/lib/apt/lists/*
RUN set -eu; \
    case "${TARGETARCH:-amd64}" in \
      amd64) target=linux-x64 ;; \
      arm64) target=linux-arm64 ;; \
      *) echo "unsupported architecture: ${TARGETARCH}" >&2; exit 1 ;; \
    esac; \
    archive="aether-v${AETHER_VERSION}-${target}.tar.gz"; \
    base="https://github.com/google/aetherux/releases/download/v${AETHER_VERSION}"; \
    mkdir -p /opt/aether; \
    curl -fsSLo "/tmp/${archive}" "${base}/${archive}"; \
    curl -fsSLo "/tmp/${archive}.sha256" "${base}/${archive}.sha256"; \
    (cd /tmp && echo "$(cut -d' ' -f1 "${archive}.sha256")  ${archive}" | sha256sum -c -); \
    tar -xzf "/tmp/${archive}" --strip-components=1 -C /opt/aether; \
    rm -f "/tmp/${archive}" "/tmp/${archive}.sha256"; \
    chmod +x /opt/aether/bin/*; \
    ln -s /opt/aether/bin/aether /usr/local/bin/aether; \
    ln -s /opt/aether/bin/aether_render /usr/local/bin/aether_render
ENV PATH="/opt/aether/bin:${PATH}"
RUN /usr/local/bin/aether_render doctor --json >/dev/null && \
    printf '{"jsonrpc":"2.0","id":1,"method":"ping"}\n' | /usr/local/bin/aether mcp | grep '"id":1' >/dev/null
# The MCP Registry checks that the image belongs to this server (server.json).
LABEL io.modelcontextprotocol.server.name="io.github.google/aetherux"
ENTRYPOINT ["/usr/local/bin/aether", "mcp"]
