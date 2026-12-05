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

# =========================================================================
# Aether Master Makefile
# =========================================================================

.DEFAULT_GOAL := help
.PHONY: all help dev server build build-server stop restart status doctor setup check-prereqs test test-web test-rust check-sizes evals evals-smoke lint format dist dist-mcp dist-npm dist-smoke clean run-android run-ios sync build-android build-android-release build-ios build-flutter

# -------------------------------------------------------------------------
# 1. Interactive Help Catalog
# -------------------------------------------------------------------------
help: ## Display this interactive command catalog
	@echo ""
	@printf " \033[1;36m╔═══════════════════════════════════════════════════════════════╗\033[0m\n"
	@printf " \033[1;36m║                  Aether Developer Tooling                     ║\033[0m\n"
	@printf " \033[1;36m╚═══════════════════════════════════════════════════════════════╝\033[0m\n"
	@echo ""
	@printf " \033[1;33mUsage:\033[0m make \033[36m<target>\033[0m\n"
	@echo ""
	@printf " \033[1;37m🚀 Development & Server Lifecycle:\033[0m\n"
	@awk -F '## ' '/^[a-zA-Z_-]+.*:.*## 🚀/ {split($$1, a, ":"); target = a[1]; desc = $$2; sub(/^[^ ]+ +/, "", desc); printf "   \033[1;32m%-16s\033[0m %s\n", target, desc}' $(MAKEFILE_LIST)
	@echo ""
	@printf " \033[1;37m📱 Mobile Platforms & Execution:\033[0m\n"
	@awk -F '## ' '/^[a-zA-Z_-]+.*:.*## 📱/ {split($$1, a, ":"); target = a[1]; desc = $$2; sub(/^[^ ]+ +/, "", desc); printf "   \033[1;32m%-16s\033[0m %s\n", target, desc}' $(MAKEFILE_LIST)
	@echo ""
	@printf " \033[1;37m🩺 Onboarding & Diagnostics:\033[0m\n"
	@awk -F '## ' '/^[a-zA-Z_-]+.*:.*## 🩺/ {split($$1, a, ":"); target = a[1]; desc = $$2; sub(/^[^ ]+ +/, "", desc); printf "   \033[1;32m%-16s\033[0m %s\n", target, desc}' $(MAKEFILE_LIST)
	@echo ""
	@printf " \033[1;37m🧪 Testing & Quality Assurance:\033[0m\n"
	@awk -F '## ' '/^[a-zA-Z_-]+.*:.*## 🧪/ {split($$1, a, ":"); target = a[1]; desc = $$2; sub(/^[^ ]+ +/, "", desc); printf "   \033[1;32m%-16s\033[0m %s\n", target, desc}' $(MAKEFILE_LIST)
	@echo ""
	@printf " \033[1;37m🧹 Maintenance:\033[0m\n"
	@awk -F '## ' '/^[a-zA-Z_-]+.*:.*## 🧹/ {split($$1, a, ":"); target = a[1]; desc = $$2; sub(/^[^ ]+ +/, "", desc); printf "   \033[1;32m%-16s\033[0m %s\n", target, desc}' $(MAKEFILE_LIST)
	@echo ""

# -------------------------------------------------------------------------
# 2. Diagnostics & Onboarding
# -------------------------------------------------------------------------
doctor: ## 🩺 Run environment health check and verify required compilers
	@./bin/aether doctor

setup: ## 🩺 Install local dependencies and build platform tools
	@./bin/aether setup

check-prereqs:
	@if [ -z "$$CI" ]; then \
		./bin/aether doctor --quiet || exit 1; \
	fi

# -------------------------------------------------------------------------
# 3. Development & Server Lifecycle (Delegates to bin/aether)
# -------------------------------------------------------------------------
dev: ## 🚀 Start live dev server on http://127.0.0.1:8080 with Studio
	@./bin/aether dev start

server: ## 🚀 Start production server on http://127.0.0.1:8080
	@./bin/aether server start

build: ## 🚀 Compile active application layouts, scripts, and asset harnesses
	@./bin/aether build

build-server: ## 🚀 Compile Aether platform server, Studio workbench, and Web SDK
	@./bin/aether build-server

stop: ## 🚀 Stop background server
	@./bin/aether dev stop

restart: ## 🚀 Restart development server
	@./bin/aether dev restart

status: ## 🚀 Check server health and active ports
	@./bin/aether dev status

# -------------------------------------------------------------------------
# 4. Mobile Platforms & Execution
# -------------------------------------------------------------------------
run-android: ## 📱 Launch Android app on connected device / emulator
	@./bin/aether run android

run-ios: ## 📱 Launch iOS app on simulator
	@./bin/aether run ios

sync: ## 📱 Sync workspace changes between remote host & local device
	@./bin/aether sync

codegen: ## 🚀 Generate zero-copy Rust, Kotlin, Swift, and Dart node accessors from layout.proto
	@python3 tools/gen_node_accessors.py \
		--proto protocol/layout.proto \
		--rust_out core/src/jni_node_accessors.rs \
		--rust_c_out core/src/c_node_accessors.rs \
		--rust_shallow_copy_out core/src/node_shallow_copy.rs \
		--kotlin_bridge_out client/android/compose/sdk/src/com/google/aetherux/render/UpbNodeBridge.kt \
		--kotlin_node_out client/android/compose/sdk/src/com/google/aetherux/render/UpbNode.kt \
		--swift_bridge_out client/ios/swiftui/sdk/UpbNodeBridge.swift \
		--swift_node_out client/ios/swiftui/sdk/UpbNode.swift \
		--handwritten_rust core/src/c_node_tree.rs \
		--handwritten_rust core/src/c_fast_text_and_scene.rs \
		--handwritten_rust core/src/entity_arena.rs \
		--handwritten_swift client/ios/swiftui/sdk/UpbTree.swift \
		--swift_enum_mirrors client/ios/swiftui/sdk/UpbTreeControls.swift
	@python3 client/flutter/tools/gen_dart_accessors.py \
		--proto protocol/layout.proto \
		--shared_codegen tools/gen_node_accessors.py \
		--dart_bridge_out client/flutter/sdk/lib/src/ffi/upb_node_bridge.g.dart \
		--dart_node_out client/flutter/sdk/lib/src/ffi/upb_node.g.dart \
		--handwritten_rust client/core/flutter/src/lib.rs \
		--handwritten_rust core/src/c_bridge.rs \
		--handwritten_rust core/src/c_node_tree.rs \
		--handwritten_rust core/src/c_fast_text_and_scene.rs \
		--handwritten_rust core/src/entity_arena.rs \
		--handwritten_dart client/flutter/sdk/lib/src/ffi/core_bridge.dart \
		--handwritten_dart client/flutter/sdk/lib/src/ffi/upb_tree.dart

build-android: codegen ## 📱 Compile Android Compose debug APK
	@./bin/aether build --platform=android

build-android-release: codegen ## 📱 Compile Android Play Store release bundle (.aab) and APK
	@./bin/aether build --platform=android --release

build-ios: codegen ## 📱 Compile iOS SwiftUI app harness
	@./bin/aether build --platform=ios

build-flutter: codegen ## 📱 Stage Flutter client package and bundle assets
	@./bin/aether build --platform=flutter

# -------------------------------------------------------------------------
# 5. Testing & Code Quality
# -------------------------------------------------------------------------
test: ## 🧪 Run full test suite (Web, Rust, Kotlin)
	@./bin/aether test all

test-web: ## 🧪 Run fast client micro-runtime tests
	@./bin/aether test web

test-rust: ## 🧪 Run cargo test across all Rust crates
	@./bin/aether test rust

check-sizes: ## 🧪 Verify release binary size ratchets and localized benchmark docs
	@./bin/aether test size

evals: ## 🧪 Run LLM codegen & design-to-code evaluation suite
	@./bin/aether evals $(ARGS)

evals-smoke: ## 🧪 Run offline CI smoke evaluation suite (zero API keys)
	@./bin/aether evals --arm=smoke --fit --judge

lint: ## 🧪 Run ESLint and Clippy linter checks
	@./bin/aether lint

format: ## 🧪 Auto-format source code across all languages
	@./bin/aether format

# -------------------------------------------------------------------------
# 6. Release & Distribution
# -------------------------------------------------------------------------
dist: ## 📦 Package standalone binary distribution (.tar.gz) and SHA-256 checksums
	@python3 tools/package_distribution.py $(ARGS)

dist-mcp: ## 📦 Package Aether MCP (one binary + fonts + render adapters) and font packs
	@python3 tools/package_distribution.py --flavor mcp $(ARGS)

dist-npm: ## 📦 Build the @aetherux/mcp npm packages from the mcp tarballs (VERSION=x.y.z)
	@python3 tools/package_npm.py --version $(VERSION) $(ARGS)

dist-smoke: ## 🧪 Smoke-test a release tarball from a scratch HOME (TARBALL=..., PACKS=dir)
	@sh tools/testing/dist_smoke.sh $(TARBALL) $(PACKS)

# -------------------------------------------------------------------------
# 7. Housekeeping
# -------------------------------------------------------------------------
clean: ## 🧹 Purge all build artifacts, dist folders, and caches
	@./bin/aether clean
