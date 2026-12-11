# Agent usage

A reference plugin with one panel on the left and no process. The page asks
Lattice for `app.agent-usage`, which the manifest declares with
`app-read = ["agent-usage"]`.

The value is what the Agent's runtime has already cached for each provider.
Reading it never asks a provider for fresh numbers and never reads the
Keychain, so an open panel costs nothing. Until the Agent page has reported a
snapshot the value is `{ "available": false }`, and the panel says so.
