# Recipe: work that runs while the app is unseen

The web, iOS, Android, macOS and Linux refuse Contract calls to
[`@exact/background`](../../../../modules/PACKAGES.md#exactbackground),
including `queryAvailability`, `registerSync` and `requestSync`.
LLP 1209.003 D2 and LLP 1266.003 describe the planned scheduling
and background execution on each host.

A **standalone iOS build** can register tasks before the first scene
connects. Declare [`background_tasks`](../../APP-JSON.md#system-integration)
in `app.json`. Name a zero-argument Contract app source returning
`unit`, `bool` or `string` and export the handler from `app.ts`. The build
requires bundled bytecode and refuses `delivery.json` with these tasks.
Registration alone does not establish that the system will relaunch the
installed app.

When the wake comes from an iOS framework, such as HealthKit, your own
Swift module can [run a handler of
`app.ts`](../../../../modules/AUTHORING.md#read-new-health-samples-while-the-app-is-closed)
for it.

The Android and desktop scheduling adapters do not make the package
operations callable from Contract. The web excludes the package.
