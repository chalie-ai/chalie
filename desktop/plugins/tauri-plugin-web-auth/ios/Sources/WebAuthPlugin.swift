import AuthenticationServices
import SwiftRs
import Tauri
import UIKit

class AuthenticateArgs: Decodable {
  let url: String
  let callbackScheme: String
}

class WebAuthPlugin: Plugin, ASWebAuthenticationPresentationContextProviding {
  private var session: ASWebAuthenticationSession?

  @objc public func authenticate(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(AuthenticateArgs.self)
    guard let url = URL(string: args.url) else {
      invoke.reject("FAILED")
      return
    }
    DispatchQueue.main.async { [self] in
      let session = ASWebAuthenticationSession(
        url: url, callbackURLScheme: args.callbackScheme
      ) { [weak self] callback, error in
        self?.session = nil
        if let callback {
          invoke.resolve(["url": callback.absoluteString])
        } else if (error as? ASWebAuthenticationSessionError)?.code == .canceledLogin {
          invoke.reject("CANCELLED")
        } else {
          invoke.reject("FAILED")
        }
      }
      session.presentationContextProvider = self
      self.session = session
      if !session.start() {
        self.session = nil
        invoke.reject("FAILED")
      }
    }
  }

  func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
    return manager.viewController?.view.window ?? ASPresentationAnchor()
  }
}

@_cdecl("init_plugin_web_auth")
func initPlugin() -> Plugin {
  return WebAuthPlugin()
}
