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

import AetherUXSdk
import Foundation

#if canImport(ThreeLiveRuntime)
  import ThreeLiveRuntime
  #if canImport(ThreeLiveKernels)
    import ThreeLiveKernels
  #endif

  private let threeLiveModuleName = "@aether/three-live"
  private let threeLiveKernelExtension = "three-live"
  private let threeLiveLimitsJSON =
    #"{"loopIterations":250000,"recursion":256,"stackSlots":262144,"callCeilingMs":5000,"loadCeilingMs":10000}"#
  private let bundledIndexName = "aether_script_modules.json"
  private let fallbackAssetNames = [
    "three_live_host_bridge.js",
    "three-live-compiler-bundle.min.js",
    "three-live-kits.min.js",
    "three_live_host_init.js",
  ]

  /// Installs `AetherThreeCompilerBackend` as the active `ThreeCompilerBackend` so `@aether/three-live`
  /// compiles GLB / USDZ scenes and runs AI protocol calls inside Aether's single Boa runtime.
  public func installHostedThreeCompilerBackend() {
    ThreeCompiler.setBackend(AetherThreeCompilerBackend.shared)
  }

  private final class AetherNoRedirectDelegate: NSObject, URLSessionTaskDelegate, Sendable {
    func urlSession(
      _ session: URLSession,
      task: URLSessionTask,
      willPerformHTTPRedirection response: HTTPURLResponse,
      newRequest request: URLRequest,
      completionHandler: @escaping (URLRequest?) -> Void
    ) {
      completionHandler(nil)
    }
  }

  private let aetherNoRedirectSession: URLSession = {
    let config = URLSessionConfiguration.ephemeral
    return URLSession(
      configuration: config, delegate: AetherNoRedirectDelegate(), delegateQueue: nil)
  }()

  /// Creates a Three-Live `AIProvider` bound to an Aether `NativeViewScope`'s capability grants.
  ///
  /// Outbound model endpoint requests require both `ai` and `network` capabilities on the active
  /// route, must pass `NativeViewScope.isNetworkUrlAllowed(_:)`, and disable HTTP redirects.
  public func makeAetherAIProvider(
    scope: NativeViewScope,
    endpoint: String,
    model: String? = nil,
    headers: [String: String] = [:]
  ) throws -> AIProvider {
    guard
      let chatProvider = AIChatProvider(
        endpoint: endpoint,
        model: model,
        headers: headers,
        session: aetherNoRedirectSession,
        capabilities: ThreeLiveCapabilities.parse(scope.capabilitySpec())
      )
    else {
      throw AIEditError("ai-chat: endpoint must be an https:// URL (or http:// on localhost).")
    }
    return AetherScopedAIProvider(scope: scope, endpoint: endpoint, inner: chatProvider)
  }

  private final class AetherScopedAIProvider: AIProvider, @unchecked Sendable {
    private let scope: NativeViewScope
    private let endpoint: String
    private let inner: AIChatProvider

    init(scope: NativeViewScope, endpoint: String, inner: AIChatProvider) {
      self.scope = scope
      self.endpoint = endpoint
      self.inner = inner
    }

    func complete(_ messages: [AIChatMessage]) async throws -> String {
      guard
        scope.hasCapability("ai"),
        scope.hasCapability("network"),
        scope.isNetworkUrlAllowed(endpoint)
      else {
        throw AIEditError(
          "ThreeLive AI endpoint denied by Aether route capability policy (requires 'ai' and 'network')."
        )
      }
      inner.capabilities = ThreeLiveCapabilities.parse(scope.capabilitySpec())
      return try await inner.complete(messages)
    }
  }

  /// Hosted `ThreeCompilerBackend` executing `three-live-compiler-bundle.min.js` inside an isolated
  /// realm of Aether's Boa runtime, accelerated by Boa-free C-ABI v1 `ThreeLiveKernels`.
  public final class AetherThreeCompilerBackend: ThreeCompilerBackend, @unchecked Sendable {
    public static let shared = AetherThreeCompilerBackend()

    private let lock = NSLock()
    private var kernelsRegistered = false
    private var moduleRegistered = false

    private init() {}

    func resetForTesting() {
      lock.lock()
      moduleRegistered = false
      lock.unlock()
    }

    private func ensureKernelsRegisteredLocked() {
      guard !kernelsRegistered else { return }
      #if canImport(ThreeLiveKernels)
        let descriptors = ThreeLiveKernels.descriptors()
        if let base = descriptors.baseAddress, descriptors.count > 0 {
          let freePtr = unsafeBitCast(
            three_live_kernel_free
              as @convention(c) (UnsafeMutablePointer<UInt8>?, Int) -> Void,
            to: UnsafeRawPointer.self
          )
          if (try? ScriptModules.registerKernelTable(
            extension: threeLiveKernelExtension,
            table: UnsafeRawPointer(base),
            count: descriptors.count,
            abiVersion: ThreeLiveKernels.abiVersion,
            free: freePtr
          )) != nil {
            kernelsRegistered = true
          }
        }
      #endif
    }

    func ensureModuleRegistered(bundle: Bundle = .main) throws {
      lock.lock()
      defer { lock.unlock() }
      if moduleRegistered { return }
      ensureKernelsRegisteredLocked()

      if try tryRegisterFromStagedIndex(bundle: bundle) {
        moduleRegistered = true
        return
      }
      for candidate in Bundle.allBundles where candidate !== bundle {
        if try tryRegisterFromStagedIndex(bundle: candidate) {
          moduleRegistered = true
          return
        }
      }

      guard let sources = loadFallbackSources(primaryBundle: bundle) else {
        throw ThreeCompilerError.compilationFailed(
          "Three-Live hosted compiler bundle resources are missing; stage script_modules or bundle three_live_ios resources."
        )
      }
      do {
        try ScriptModules.register(
          name: threeLiveModuleName,
          sources: sources,
          limitsJSON: threeLiveLimitsJSON,
          kernelExtensions: [threeLiveKernelExtension]
        )
        moduleRegistered = true
      } catch let error as ScriptModules.ScriptModuleError {
        throw ThreeCompilerError.compilationFailed(error.description)
      }
    }

    private func tryRegisterFromStagedIndex(bundle: Bundle) throws -> Bool {
      guard
        let resourceURL = bundle.resourceURL,
        let indexData = try? Data(contentsOf: resourceURL.appendingPathComponent(bundledIndexName)),
        let indexText = String(data: indexData, encoding: .utf8),
        indexText.contains(threeLiveModuleName)
      else {
        return false
      }
      do {
        return try ScriptModules.registerBundled(bundle: bundle)
      } catch let error as ScriptModules.ScriptModuleError {
        throw ThreeCompilerError.compilationFailed(error.description)
      }
    }

    private func loadFallbackSources(primaryBundle: Bundle) -> [String]? {
      let bundles = [primaryBundle] + Bundle.allBundles.filter { $0 !== primaryBundle }
      for bundle in bundles {
        guard let base = bundle.resourceURL else { continue }
        for subdir in ["aether_three_live", ""] {
          let dir = subdir.isEmpty ? base : base.appendingPathComponent(subdir)
          var loaded: [String] = []
          for name in fallbackAssetNames {
            guard
              let data = try? Data(contentsOf: dir.appendingPathComponent(name)),
              let text = String(data: data, encoding: .utf8)
            else {
              loaded.removeAll()
              break
            }
            loaded.append(text)
          }
          if loaded.count == fallbackAssetNames.count {
            return loaded
          }
        }
      }
      return nil
    }

    private func callBytes(_ functionPath: String, args: [ScriptModules.Arg]) throws -> Data {
      try ensureModuleRegistered()
      let value: ScriptModules.Value
      do {
        value = try ScriptModules.call(
          name: threeLiveModuleName,
          functionPath: functionPath,
          args: args
        )
      } catch let error as ScriptModules.ScriptModuleError {
        throw ThreeCompilerError.compilationFailed(error.description)
      }
      guard case .bytes(let data) = value else {
        throw ThreeCompilerError.compilationFailed(
          "Three-Live \(functionPath) returned a non-binary value"
        )
      }
      guard !data.isEmpty else {
        throw ThreeCompilerError.emptyResult(functionPath)
      }
      return data
    }

    public func compileToGLBSync(_ script: String) throws -> Data {
      try callBytes("ThreeEngine.compileToGLB", args: [.string(script)])
    }

    public func compileToUSDZSync(_ script: String) throws -> Data {
      try callBytes("ThreeEngine.compileToUSDZ", args: [.string(script)])
    }

    public func glbToUSDZSync(_ glbData: Data) throws -> Data {
      guard !glbData.isEmpty else {
        throw ThreeCompilerError.compilationFailed("Null or empty GLB data provided")
      }
      return try callBytes("ThreeEngine.glbToUSDZ", args: [.bytes(glbData)])
    }

    public func aiCall(_ request: String, onCompilerThread: Bool) async throws -> String {
      _ = onCompilerThread
      return try await ThreeCompiler.offloadToCompilerThread {
        do {
          try self.ensureModuleRegistered()
          let value = try ScriptModules.call(
            name: threeLiveModuleName,
            functionPath: "ThreeEngine.aiCall",
            args: [.string(request)]
          )
          switch value {
          case .string(let text), .json(let text):
            return text
          default:
            return #"{"error":"unexpected aiCall return type"}"#
          }
        } catch let error as ThreeCompilerError {
          return Self.errorJSON(error.localizedDescription)
        } catch let error as ScriptModules.ScriptModuleError {
          return Self.errorJSON(error.description)
        } catch {
          return Self.errorJSON(error.localizedDescription)
        }
      }
    }

    private static func errorJSON(_ message: String) -> String {
      if let data = try? JSONSerialization.data(withJSONObject: ["error": message]),
        let text = String(data: data, encoding: .utf8)
      {
        return text
      }
      return #"{"error":"aiCall failed"}"#
    }
  }
#endif
