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
import MapKit
import SwiftUI

#if canImport(UIKit)
  import UIKit

  public struct NativeMapViewRepresentable: UIViewRepresentable {
    public var latitude: Double
    public var longitude: Double
    public var zoom: Double
    public var markerTitle: String?

    public init(
      latitude: Double,
      longitude: Double,
      zoom: Double = 14.0,
      markerTitle: String? = nil
    ) {
      self.latitude = latitude
      self.longitude = longitude
      self.zoom = zoom
      self.markerTitle = markerTitle
    }

    public func makeUIView(context: Context) -> MKMapView {
      let mapView = MKMapView()
      mapView.layer.cornerRadius = 12
      mapView.clipsToBounds = true
      updateMapView(mapView)
      return mapView
    }

    public func updateUIView(_ uiView: MKMapView, context: Context) {
      updateMapView(uiView)
    }

    private func updateMapView(_ mapView: MKMapView) {
      let center = CLLocationCoordinate2D(latitude: latitude, longitude: longitude)
      let span = MKCoordinateSpan(
        latitudeDelta: max(0.001, 180.0 / pow(2.0, zoom)),
        longitudeDelta: max(0.001, 180.0 / pow(2.0, zoom))
      )
      let region = MKCoordinateRegion(center: center, span: span)
      mapView.setRegion(region, animated: true)

      mapView.removeAnnotations(mapView.annotations)
      let annotation = MKPointAnnotation()
      annotation.coordinate = center
      annotation.title = markerTitle ?? "Location (\(latitude), \(longitude))"
      mapView.addAnnotation(annotation)
    }
  }
#elseif canImport(AppKit)
  import AppKit

  public struct NativeMapViewRepresentable: NSViewRepresentable {
    public var latitude: Double
    public var longitude: Double
    public var zoom: Double
    public var markerTitle: String?

    public init(
      latitude: Double,
      longitude: Double,
      zoom: Double = 14.0,
      markerTitle: String? = nil
    ) {
      self.latitude = latitude
      self.longitude = longitude
      self.zoom = zoom
      self.markerTitle = markerTitle
    }

    public func makeNSView(context: Context) -> MKMapView {
      let mapView = MKMapView()
      mapView.wantsLayer = true
      mapView.layer?.cornerRadius = 12
      mapView.layer?.masksToBounds = true
      updateMapView(mapView)
      return mapView
    }

    public func updateNSView(_ nsView: MKMapView, context: Context) {
      updateMapView(nsView)
    }

    private func updateMapView(_ mapView: MKMapView) {
      let center = CLLocationCoordinate2D(latitude: latitude, longitude: longitude)
      let span = MKCoordinateSpan(
        latitudeDelta: max(0.001, 180.0 / pow(2.0, zoom)),
        longitudeDelta: max(0.001, 180.0 / pow(2.0, zoom))
      )
      let region = MKCoordinateRegion(center: center, span: span)
      mapView.setRegion(region, animated: true)

      mapView.removeAnnotations(mapView.annotations)
      let annotation = MKPointAnnotation()
      annotation.coordinate = center
      annotation.title = markerTitle ?? "Location (\(latitude), \(longitude))"
      mapView.addAnnotation(annotation)
    }
  }
#endif

private let mapsPolicy = NativeViewPolicy(
  declaredCapabilities: ["network"],
  untrustedAllow: ["network"],
  untrustedBlocked: false,
  networkSchemes: ["https"]
)

/// Registers `@aether/maps` (`component: "NativeMapView"`). Called by the generated registry.
public func registerNativeMapView() {
  NativeViews.register("NativeMapView", policy: mapsPolicy) { scope in
    guard scope.hasCapability("network") else {
      return scope.fallback()
    }
    let props = scope.props
    let lat = props.number("latitude") ?? 37.4220
    let lng = props.number("longitude") ?? -122.0841
    let zoom = props.number("zoom") ?? 14.0
    let markerTitle = props.string("markerTitle") ?? props.string("marker_title")

    return AnyView(
      NativeMapViewRepresentable(
        latitude: lat,
        longitude: lng,
        zoom: zoom,
        markerTitle: markerTitle
      )
      .frame(height: 220)
      .cornerRadius(12)
    )
  }
}
