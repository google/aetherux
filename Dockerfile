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

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl python3 tar && rm -rf /var/lib/apt/lists/*
RUN mkdir -p /opt/aether && \
    curl -fsSL "https://github.com/google/aetherux/releases/download/v1.0.0/aether-v1.0.0-linux-x64.tar.gz" | tar -xz --strip-components=1 -C /opt/aether && \
    chmod +x /opt/aether/bin/* && \
    ln -s /opt/aether/bin/aether /usr/local/bin/aether && \
    ln -s /opt/aether/bin/aether_render /usr/local/bin/aether_render
ENV PATH="/opt/aether/bin:${PATH}"
ENTRYPOINT ["/usr/local/bin/aether", "mcp"]
