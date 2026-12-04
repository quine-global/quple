import UIKit
import React
import React_RCTAppDelegate
import ReactAppDependencyProvider

// Quple uses the UIScene lifecycle: apps built with the iOS 27 SDK that
// don't are stopped at launch on iOS 27 (a breakpoint trap in
// _UIApplicationEvaluateRuntimeIssueForNoSceneLifecycleAdoption). So the
// app delegate only makes React Native's factory; SceneDelegate (below,
// named in Info.plist's UIApplicationSceneManifest) makes the window and
// starts React Native in it, and hands sign-in redirects back.
@main
class AppDelegate: UIResponder, UIApplicationDelegate, RNAppAuthAuthorizationFlowManager {
  // The scene's window, kept here too for code that looks for the app
  // delegate's window.
  var window: UIWindow?
  // React Native's root view controller, made with the first scene and
  // handed to any scene that connects after it.
  var rootViewController: UIViewController?

  var reactNativeDelegate: ReactNativeDelegate?
  var reactNativeFactory: RCTReactNativeFactory?

  // Quine sign-in (react-native-app-auth): the flow in progress, which the
  // redirect back to com.quineglobal.quple:/oauth resumes.
  weak var authorizationFlowManagerDelegate: RNAppAuthAuthorizationFlowManagerDelegate?

  func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
  ) -> Bool {
    let delegate = ReactNativeDelegate()
    let factory = RCTReactNativeFactory(delegate: delegate)
    delegate.dependencyProvider = RCTAppDependencyProvider()

    reactNativeDelegate = delegate
    reactNativeFactory = factory
    return true
  }

  func application(
    _ application: UIApplication,
    configurationForConnecting connectingSceneSession: UISceneSession,
    options: UIScene.ConnectionOptions
  ) -> UISceneConfiguration {
    UISceneConfiguration(name: "Default", sessionRole: connectingSceneSession.role)
  }

  // A URL opened with Quple: the sign-in redirect, or else React Native's Linking.
  func handle(url: URL) {
    if let flow = authorizationFlowManagerDelegate, flow.resumeExternalUserAgentFlow(with: url) {
      return
    }
    _ = RCTLinkingManager.application(UIApplication.shared, open: url, options: [:])
  }
}

class SceneDelegate: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?

  func scene(
    _ scene: UIScene,
    willConnectTo session: UISceneSession,
    options connectionOptions: UIScene.ConnectionOptions
  ) {
    guard let windowScene = scene as? UIWindowScene,
          let app = UIApplication.shared.delegate as? AppDelegate,
          let factory = app.reactNativeFactory else { return }

    let window = UIWindow(windowScene: windowScene)
    self.window = window

    // iOS can disconnect the scene while Quple is in the background (as it
    // is under CallKit's incoming-call screen) and connect a new one when
    // it comes back. React Native starts once, with the first scene: a
    // later one gets the same root view, so the app carries on where it
    // was. Starting it again remounted the whole app, which lost a call
    // that was ringing (its invite is only delivered once).
    if let root = app.rootViewController {
      app.window?.rootViewController = nil
      app.window = window
      window.rootViewController = root
      window.makeKeyAndVisible()
      for context in connectionOptions.urlContexts {
        app.handle(url: context.url)
      }
      return
    }
    app.window = window

    // Launched by opening a URL: React Native's Linking.getInitialURL reads it here.
    var launchOptions: [AnyHashable: Any] = [:]
    if let url = connectionOptions.urlContexts.first?.url {
      launchOptions[UIApplication.LaunchOptionsKey.url] = url
    }

    factory.startReactNative(
      withModuleName: "QupleMobile",
      in: window,
      launchOptions: launchOptions
    )
    app.rootViewController = window.rootViewController
  }

  func scene(_ scene: UIScene, openURLContexts URLContexts: Set<UIOpenURLContext>) {
    guard let app = UIApplication.shared.delegate as? AppDelegate else { return }
    for context in URLContexts {
      app.handle(url: context.url)
    }
  }
}

class ReactNativeDelegate: RCTDefaultReactNativeFactoryDelegate {
  override func sourceURL(for bridge: RCTBridge) -> URL? {
    self.bundleURL()
  }

  override func bundleURL() -> URL? {
#if DEBUG
    RCTBundleURLProvider.sharedSettings().jsBundleURL(forBundleRoot: "index")
#else
    Bundle.main.url(forResource: "main", withExtension: "jsbundle")
#endif
  }
}
