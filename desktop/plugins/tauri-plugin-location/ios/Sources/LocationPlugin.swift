import CoreLocation
import SwiftRs
import Tauri
import UIKit

class LocationPlugin: Plugin, CLLocationManagerDelegate {
  private lazy var locator: CLLocationManager = {
    let locator = CLLocationManager()
    locator.delegate = self
    locator.desiredAccuracy = kCLLocationAccuracyKilometer
    return locator
  }()
  private var waiting: [Invoke] = []

  @objc public func current(_ invoke: Invoke) {
    DispatchQueue.main.async { [self] in
      waiting.append(invoke)
      ask()
    }
  }

  func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
    guard !waiting.isEmpty else { return }
    ask()
  }

  func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
    guard let coordinate = locations.last?.coordinate else { return }
    answer { $0.resolve(["lat": coordinate.latitude, "lon": coordinate.longitude]) }
  }

  func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
    answer { $0.reject("LOCATION_UNAVAILABLE") }
  }

  private func ask() {
    switch locator.authorizationStatus {
    case .notDetermined:
      locator.requestWhenInUseAuthorization()
    case .authorizedWhenInUse, .authorizedAlways:
      locator.requestLocation()
    default:
      answer { $0.reject("PERMISSION_DENIED") }
    }
  }

  private func answer(_ reply: (Invoke) -> Void) {
    let invokes = waiting
    waiting = []
    invokes.forEach(reply)
  }
}

@_cdecl("init_plugin_location")
func initPlugin() -> Plugin {
  return LocationPlugin()
}
