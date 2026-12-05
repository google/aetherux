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

# The chart-live MCP server (Mermaid-Live and D3-Live tools):
# `docker run -i --rm ghcr.io/google/chart-live`.
FROM rust:1-slim AS build
WORKDIR /src
COPY . .
RUN cargo install --locked --path crates/chart-cli --root /out

FROM debian:bookworm-slim
# A font for PNG labels.
RUN apt-get update && apt-get install -y --no-install-recommends fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /out/bin/chart-live /usr/local/bin/chart-live
RUN /usr/local/bin/chart-live --version
ENTRYPOINT ["/usr/local/bin/chart-live", "mcp"]
