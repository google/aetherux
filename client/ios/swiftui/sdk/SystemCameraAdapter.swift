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

import AVFoundation
import Foundation

#if os(iOS)
  import UIKit
  #if canImport(VisionKit)
    import VisionKit
  #endif

  /// The `CameraAdapter` `DeviceHardware` uses when the host installs none: `scan_qr` opens a
  /// full-screen system scanner and reports the first QR code it reads.
  ///
  /// The scanner is VisionKit's `DataScannerViewController` where the device supports it (iOS 16+
  /// with a Neural Engine), and an `AVCaptureMetadataOutput` preview everywhere else. Both share one
  /// screen with a system Cancel button, so the outcomes match the other platforms:
  /// - a decoded payload is `.success(payload)`;
  /// - Cancel is `CameraResult.cancelled`, which runs no continuation;
  /// - denied camera access is `CameraResult.permissionDenied`;
  /// - no camera (the Simulator) or a failed capture session is `CameraResult.unavailable`.
  ///
  /// Photo capture and image picking are not part of this adapter; a host that needs them installs
  /// its own adapter, which replaces this one.
  @MainActor
  public final class SystemCameraAdapter: NSObject, CameraAdapter {
    public nonisolated static let shared = SystemCameraAdapter()

    /// The scanner on screen, if any: one at a time, like every system picker.
    private var presented: SystemScannerViewController?

    public nonisolated override init() {
      super.init()
    }

    public nonisolated func scanQrCode(
      options: CameraOptions, completion: @escaping (String?) -> Void
    ) {
      let done = SendableBox(completion)
      cameraRequest(action: "scan_qr", options: options) { result in
        if case .success(let payload) = result {
          done.value(payload)
        } else {
          done.value(nil)
        }
      }
    }

    public nonisolated func capturePhoto(
      options: CameraOptions, completion: @escaping (String?) -> Void
    ) {
      completion(nil)
    }

    public nonisolated func requestPermission(completion: @escaping (Bool) -> Void) {
      switch AVCaptureDevice.authorizationStatus(for: .video) {
      case .authorized:
        completion(true)
      case .notDetermined:
        let done = SendableBox(completion)
        AVCaptureDevice.requestAccess(for: .video) { granted in done.value(granted) }
      default:
        completion(false)
      }
    }

    public nonisolated func cameraRequest(
      action: String, options: CameraOptions, completion: @escaping (CameraResult) -> Void
    ) {
      guard action == "scan_qr", AVCaptureDevice.default(for: .video) != nil else {
        completion(.failure(CameraResult.unavailable))
        return
      }
      let done = SendableBox(completion)
      let facing = options.facing
      requestPermission { granted in
        guard granted else {
          done.value(.failure(CameraResult.permissionDenied))
          return
        }
        Task { @MainActor in
          SystemCameraAdapter.shared.present(facing: facing) { done.value($0) }
        }
      }
    }

    private func present(
      facing: CameraOptions.Facing, completion: @escaping (CameraResult) -> Void
    ) {
      guard presented == nil, let presenter = Self.topViewController() else {
        completion(.failure(CameraResult.unavailable))
        return
      }
      let scanner = SystemScannerViewController(position: facing == .front ? .front : .back) {
        [weak self] result in
        guard let self, let scanner = self.presented else { return }
        self.presented = nil
        scanner.navigationController?.dismiss(animated: true)
        completion(result)
      }
      presented = scanner
      let navigation = UINavigationController(rootViewController: scanner)
      navigation.modalPresentationStyle = .fullScreen
      presenter.present(navigation, animated: true)
    }

    /// The topmost presented view controller of the foreground scene.
    private static func topViewController() -> UIViewController? {
      let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
      let scene = scenes.first { $0.activationState == .foregroundActive } ?? scenes.first
      guard
        let root = scene?.windows.first(where: { $0.isKeyWindow })?.rootViewController
          ?? scene?.windows.first?.rootViewController
      else { return nil }
      var top = root
      while let next = top.presentedViewController {
        top = next
      }
      return top
    }
  }

  /// Carries a non-`Sendable` completion across the hop to the main actor. Each completion runs
  /// exactly once, on whichever thread finishes the request.
  private final class SendableBox<Value>: @unchecked Sendable {
    let value: Value
    init(_ value: Value) { self.value = value }
  }

  /// The full-screen scanner: VisionKit's live scanner where supported, else an AVFoundation
  /// preview with a metadata output. Reports exactly one `CameraResult`.
  @MainActor
  final class SystemScannerViewController: UIViewController {
    private let position: AVCaptureDevice.Position
    private let onFinish: (CameraResult) -> Void
    private var finished = false
    private var session: AVCaptureSession?
    private var previewLayer: AVCaptureVideoPreviewLayer?

    init(position: AVCaptureDevice.Position, onFinish: @escaping (CameraResult) -> Void) {
      self.position = position
      self.onFinish = onFinish
      super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
      fatalError("init(coder:) is not supported")
    }

    override func viewDidLoad() {
      super.viewDidLoad()
      view.backgroundColor = .black
      navigationItem.leftBarButtonItem = UIBarButtonItem(
        systemItem: .cancel,
        primaryAction: UIAction { [weak self] _ in self?.finish(.failure(CameraResult.cancelled)) }
      )
      #if canImport(VisionKit)
        if #available(iOS 16.0, *), DataScannerViewController.isSupported,
          DataScannerViewController.isAvailable
        {
          embedDataScanner()
          return
        }
      #endif
      startCaptureSession()
    }

    override func viewDidLayoutSubviews() {
      super.viewDidLayoutSubviews()
      previewLayer?.frame = view.bounds
    }

    override func viewWillDisappear(_ animated: Bool) {
      super.viewWillDisappear(animated)
      stopCaptureSession()
    }

    fileprivate func finish(_ result: CameraResult) {
      guard !finished else { return }
      finished = true
      stopCaptureSession()
      onFinish(result)
    }

    // MARK: AVFoundation fallback

    private func startCaptureSession() {
      guard
        let device = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: position)
          ?? AVCaptureDevice.default(for: .video),
        let input = try? AVCaptureDeviceInput(device: device)
      else {
        finish(.failure(CameraResult.unavailable))
        return
      }
      let session = AVCaptureSession()
      let output = AVCaptureMetadataOutput()
      guard session.canAddInput(input), session.canAddOutput(output) else {
        finish(.failure(CameraResult.unavailable))
        return
      }
      session.addInput(input)
      session.addOutput(output)
      guard output.availableMetadataObjectTypes.contains(.qr) else {
        finish(.failure(CameraResult.unavailable))
        return
      }
      output.setMetadataObjectsDelegate(self, queue: .main)
      output.metadataObjectTypes = [.qr]

      let preview = AVCaptureVideoPreviewLayer(session: session)
      preview.videoGravity = .resizeAspectFill
      preview.frame = view.bounds
      view.layer.addSublayer(preview)
      previewLayer = preview
      self.session = session
      // `startRunning` blocks; AVFoundation asks for it off the main thread.
      let running = SendableBox(session)
      DispatchQueue.global(qos: .userInitiated).async { running.value.startRunning() }
    }

    private func stopCaptureSession() {
      guard let session else { return }
      self.session = nil
      let stopping = SendableBox(session)
      DispatchQueue.global(qos: .userInitiated).async { stopping.value.stopRunning() }
    }
  }

  extension SystemScannerViewController: AVCaptureMetadataOutputObjectsDelegate {
    nonisolated func metadataOutput(
      _ output: AVCaptureMetadataOutput, didOutput metadataObjects: [AVMetadataObject],
      from connection: AVCaptureConnection
    ) {
      let payload = metadataObjects.lazy
        .compactMap { ($0 as? AVMetadataMachineReadableCodeObject)?.stringValue }
        .first { !$0.isEmpty }
      guard let payload else { return }
      // The delegate queue is `.main`.
      MainActor.assumeIsolated { finish(.success(payload)) }
    }
  }

  #if canImport(VisionKit)
    @available(iOS 16.0, *)
    extension SystemScannerViewController: DataScannerViewControllerDelegate {
      fileprivate func embedDataScanner() {
        let scanner = DataScannerViewController(
          recognizedDataTypes: [.barcode(symbologies: [.qr])],
          qualityLevel: .balanced,
          recognizesMultipleItems: false,
          isHighFrameRateTrackingEnabled: false,
          isPinchToZoomEnabled: true,
          isGuidanceEnabled: true,
          isHighlightingEnabled: true
        )
        scanner.delegate = self
        addChild(scanner)
        scanner.view.frame = view.bounds
        scanner.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(scanner.view)
        scanner.didMove(toParent: self)
        do {
          try scanner.startScanning()
        } catch {
          finish(.failure(CameraResult.unavailable))
        }
      }

      func dataScanner(
        _ dataScanner: DataScannerViewController, didAdd addedItems: [RecognizedItem],
        allItems: [RecognizedItem]
      ) {
        for item in addedItems {
          if case .barcode(let barcode) = item, let payload = barcode.payloadStringValue,
            !payload.isEmpty
          {
            dataScanner.stopScanning()
            finish(.success(payload))
            return
          }
        }
      }

      func dataScanner(
        _ dataScanner: DataScannerViewController,
        becameUnavailableWithError error: DataScannerViewController.ScanningUnavailable
      ) {
        let denied = error == .cameraRestricted
        finish(.failure(denied ? CameraResult.permissionDenied : CameraResult.unavailable))
      }
    }
  #endif
#endif
