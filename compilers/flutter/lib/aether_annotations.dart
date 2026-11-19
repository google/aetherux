// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

/// Compile-time annotations for Aether Flutter screen metadata and resources.
library aether_annotations;

class Screen {
  final String title;
  final String? description;
  final String? lang;
  final String? dir;
  final int? revalidateSeconds;
  final String? offlineMode;
  final String? offline;
  final List<String>? channels;
  final List<String>? scriptUrls;
  final String? scriptModule;
  final String? ogImage;
  final String? statusBarStyle;
  final List<String>? permissions;
  final String? mockFile;
  final bool? trusted;

  const Screen({
    required this.title,
    this.description,
    this.lang,
    this.dir,
    this.revalidateSeconds,
    this.offlineMode,
    this.offline,
    this.channels,
    this.scriptUrls,
    this.scriptModule,
    this.ogImage,
    this.statusBarStyle,
    this.permissions,
    this.mockFile,
    this.trusted,
  });
}

class SessionState {
  final String? key;
  const SessionState([this.key]);
}

class PersistentState {
  final String? key;
  const PersistentState([this.key]);
}

class Persisted {
  final String? key;
  const Persisted([this.key]);
}

class Experiment {
  final String flag;
  const Experiment(this.flag);
}

class QueryResource {
  final String id;
  final String url;
  final int? staleTimeMs;
  final int? maxRetries;
  final int? retryBackoffMs;
  final String? persistMode;

  const QueryResource({
    required this.id,
    required this.url,
    this.staleTimeMs,
    this.maxRetries,
    this.retryBackoffMs,
    this.persistMode,
  });
}

class EntityResource {
  final String entityType;
  final String key;

  /// The State getter (or field) whose value is the entity key, for keys computed from
  /// state: `@EntityResource(entityType: 'product', keyGetter: 'productId')`.
  final String? keyGetter;
  final String? updater;
  final String? remover;

  const EntityResource({
    required this.entityType,
    this.key = '',
    this.keyGetter,
    this.updater,
    this.remover,
  });
}

class Entity {
  final String entityType;
  final String key;

  /// The State getter (or field) whose value is the entity key, for keys computed from
  /// state: `@Entity('product', keyGetter: 'productId')`.
  final String? keyGetter;
  final String? updater;
  final String? remover;

  const Entity(
    this.entityType, {
    this.key = '',
    this.keyGetter,
    this.updater,
    this.remover,
  });
}

class EntitySetResource {
  final String id;
  final String url;
  final String entityType;
  final int? staleTimeMs;
  final String? keyField;
  final String? itemsPath;

  const EntitySetResource({
    required this.id,
    required this.url,
    required this.entityType,
    this.staleTimeMs,
    this.keyField,
    this.itemsPath,
  });
}

class EntitySet {
  final String id;
  final String url;
  final String entityType;
  final int? staleTimeMs;
  final String? keyField;
  final String? itemsPath;

  const EntitySet(
    this.id, {
    required this.url,
    required this.entityType,
    this.staleTimeMs,
    this.keyField,
    this.itemsPath,
  });
}

enum PrefetchMode { none, hover, viewport, eager }

enum PageTransition { none, fade, slideLeft, slideRight, slideUp }

class NavigationOptions {
  final PrefetchMode prefetch;
  final PageTransition transition;

  const NavigationOptions({
    this.prefetch = PrefetchMode.hover,
    this.transition = PageTransition.slideLeft,
  });
}

/// Content Security Policy domain allowlists for an MCP App screen.
class McpAppCsp {
  final List<String> connectDomains;
  final List<String> resourceDomains;
  final List<String> frameDomains;
  final List<String> baseUriDomains;

  const McpAppCsp({
    this.connectDomains = const <String>[],
    this.resourceDomains = const <String>[],
    this.frameDomains = const <String>[],
    this.baseUriDomains = const <String>[],
  });
}

/// Entrypoint descriptor for an MCP App screen (`inline`, `aux_pane`, `global`).
class McpAppEntrypoint {
  final String type;
  final String title;
  final String icon;
  final Map<String, String> defaultArguments;

  const McpAppEntrypoint({
    required this.type,
    this.title = '',
    this.icon = '',
    this.defaultArguments = const <String, String>{},
  });
}

/// Marks an Aether Flutter screen as an MCP App producer (`ui://...` URI and host metadata).
class McpAppMeta {
  final String uri;
  final bool prefersBorder;
  final String domain;
  final List<String> visibility;
  final List<String> permissions;
  final McpAppCsp csp;
  final List<McpAppEntrypoint> entrypoints;

  const McpAppMeta({
    required this.uri,
    this.prefersBorder = false,
    this.domain = '',
    this.visibility = const <String>[],
    this.permissions = const <String>[],
    this.csp = const McpAppCsp(),
    this.entrypoints = const <McpAppEntrypoint>[],
  });
}

/// Embed format for `<McpApp>` (`auto`, `aether`, or `html`).
enum McpAppFormat { auto, aether, html }

/// Display mode for `<McpApp>` (`inline`, `fullscreen`, or `pip`).
enum McpAppDisplayMode { inline, fullscreen, pip }

/// Execution scope for an agent tool (`foreground`, `background`).
enum ToolScope { foreground, background, model, app }

/// Schema descriptor for a single `useTool` / `@AgentTool` parameter.
class ToolParam {
  final String type;
  final String? description;
  final bool? required;
  final List<String>? enumValues;
  final String? pattern;
  final Object? bind;
  final Map<String, ToolParam>? properties;

  const ToolParam({
    this.type = 'string',
    this.description,
    this.required,
    this.enumValues,
    this.pattern,
    this.bind,
    this.properties,
  });
}

/// Annotation for declaring a class method on `State<T>` or `StatelessWidget` as an agent tool.
class AgentTool {
  final String name;
  final String description;
  final String? title;
  final Map<String, Object?>? parameters;
  final String? form;
  final bool? autoSubmit;
  final Object? available;
  final bool? readOnly;
  final bool? consequential;
  final bool? untrustedContent;
  final List<String>? exposedTo;
  final Object? scope;
  final Object? result;

  const AgentTool({
    required this.name,
    required this.description,
    this.title,
    this.parameters,
    this.form,
    this.autoSubmit,
    this.available,
    this.readOnly,
    this.consequential,
    this.untrustedContent,
    this.exposedTo,
    this.scope,
    this.result,
  });
}

/// Registers a WebMCP / native agent tool on the enclosing screen.
void useTool(
  String name, {
  required String description,
  String? title,
  Map<String, Object?>? parameters,
  String? form,
  bool? autoSubmit,
  Object? available,
  bool? readOnly,
  bool? consequential,
  bool? untrustedContent,
  List<String>? exposedTo,
  Object? scope,
  Object? result,
  Object? Function(Map<String, dynamic> args)? execute,
}) {}

/// Reactive guest state exposed inside an MCP App (`mcp.input`, `mcp.result`, `mcp.hostContext`).
class McpAppGuestState {
  final Map<String, dynamic> input;
  final Map<String, dynamic> result;
  final Map<String, dynamic> hostContext;
  final bool active;
  final bool isStreaming;
  final bool cancelled;

  const McpAppGuestState({
    this.input = const <String, dynamic>{},
    this.result = const <String, dynamic>{},
    this.hostContext = const <String, dynamic>{},
    this.active = false,
    this.isStreaming = false,
    this.cancelled = false,
  });
}

/// Ambient MCP App guest state handle (`mcp.input`, `mcp.result`, `mcp.hostContext`, `mcp.active`).
const McpAppGuestState mcp = McpAppGuestState();

/// Returns the ambient MCP App guest state handle.
McpAppGuestState useMcpApp() => mcp;

/// MCP App guest bridge actions (`Aether.mcpApp.*`).
class AetherMcpApp {
  const AetherMcpApp();

  bool get isActive => false;
  Map<String, dynamic> get hostContext => const <String, dynamic>{};

  void callTool(String name, [Map<String, Object?>? args]) {}
  void callServerTool(String name, [Map<String, Object?>? args]) {}
  void sendMessage(Object? content, [String? role]) {}
  void updateModelContext(Map<String, Object?> context) {}
  void openLink(String url) {}
  void requestDisplayMode(Object mode) {}
  void downloadFile(Map<String, Object?> contents) {}
  void requestTeardown() {}
  void onTeardown(void Function() fn) {}
}

/// Non-secret account display metadata exposed under `sys.auth.account`.
class AetherAuthAccount {
  final String id;
  final String displayName;
  final String email;
  final String avatarUrl;

  const AetherAuthAccount({
    this.id = '',
    this.displayName = '',
    this.email = '',
    this.avatarUrl = '',
  });
}

/// Auth state and commands returned by [useAuth].
class AetherAuth {
  final String status;
  final AetherAuthAccount account;
  final List<AetherAuthAccount> accounts;

  const AetherAuth({
    this.status = 'unknown',
    this.account = const AetherAuthAccount(),
    this.accounts = const <AetherAuthAccount>[],
  });

  void signIn([Map<String, Object?>? options]) {}
  void signOut() {}
  void switchAccount(String accountId) {}
  void refresh() {}
}

/// Reads `sys.auth.*` and provides `signIn`, `signOut`, and `switchAccount`.
AetherAuth useAuth() => const AetherAuth();

/// Push notification state and commands returned by [useNotifications].
class AetherNotifications {
  final String permission;
  final bool registered;

  const AetherNotifications({
    this.permission = 'default',
    this.registered = false,
  });

  void requestPermission() {}
  void register() {}
  void unregister() {}
}

/// Reads `sys.notifications.*` and provides `requestPermission`, `register`, and `unregister`.
AetherNotifications useNotifications() => const AetherNotifications();

/// Imperative camera / QR / photo picker bridge (`Aether.camera.*`).
class AetherCamera {
  const AetherCamera();

  void scanQr([Map<String, Object?>? options]) {}
  void pickImage([Map<String, Object?>? options]) {}
}

/// Top-level `Aether` namespace for the MCP App guest bridge and imperative camera actions.
class Aether {
  const Aether._();
  static const AetherMcpApp mcpApp = AetherMcpApp();
  static const AetherCamera camera = AetherCamera();
}
