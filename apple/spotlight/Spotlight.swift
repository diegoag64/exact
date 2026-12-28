import CoreSpotlight

@MainActor func spotlightLocation(_ activity: NSUserActivity) -> String? {
  guard activity.activityType == CSSearchableItemActionType,
    let identifier = activity.userInfo?[CSSearchableItemActivityIdentifier] as? String,
    !identifier.isEmpty
  else { return nil }
  let route = appSpotlightRoute(identifier)
  guard route.hasPrefix("/"), !route.hasPrefix("//") else {
    NSLog("Exact refused the Spotlight route. Return a local path starting with a single slash.")
    return nil
  }
  return route
}
