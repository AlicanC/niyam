# Original brief

> Captured verbatim as the starting point for the design. Decisions live in separate docs.

i want to create a proper system where its easy to manage authorization and what not.

one primitve should be actions. things that you can do on the platform.
another should be events: changes and stuff on the system
another could be state: data actors can read
another should be actors: who take actions and observe events

i will do this for starnova first

i'm not sure if this is enough but the idea is:

a user can act on the webpage like change display name, change avatar, etc.
a user can create an api key that acts like themselves, with possible restrictions.
a user can create an organization and act like that organization. an organization is an actor.
a user can create an api key that acts as the organization, with possible restrictions.

so a user/org can be actors, and after that a ruleset or something is applied that further restrict what they can do which is used with api keys and such.

there should be support for approvals. for example an org might say: creating an api key should require M-of-N approvals from these members.

roles could be a thing. an admin would have an unrestricted role, but a billing role could come with a ruleset that only allows billing information to be read or changed.

so a user that is in an organization with billing role could create an api key that can act as the organization with readonly settings. so actor would be the org, the billing role would add a ruleset, and another ruleset would disable writing.

every action should be traced back to a user or users. for example when a billing change happens, the actor would be the org, but the user acting as the org would be visible. also if the action required approval the approvers would be visible too.

or maybe the actor shouldn't be the org but the user? for example, when a user in an org publishes a post in the news feed of an app/game, should this be displayed as the user posting it or the org posting it? maybe it should be an option when acting to if the action should be attributed to the user or the org???

lets say we define actions and events somewhere. how could we generate a GraphQL schema or a REST API from these? how do we create typed webhook event handlers and such?

how can we implement advanced permissions stuff? maybe allow some code to be written in some fast scripting langauge like LUA? is_permitted(actor, action)???

how do we handle approvals? how to know if an action was done, or if it is pending approval? how would the approval system work? (we might get some inspiration from multisig wallets (Gnosis Safe) or similar systems)

how would the events map to a notification system? for example, an approver being notified when an action requires their approval, or a user is notified when a new news post is published for a game they like? how do people silence/ignore certain events? ignoring a specific event (like never notify me about any game's news posts) or ignoring a specific source (like never notify me about anything from this particular game)? how do we make certain notifications mandatory or critical, so they cannot be ignored? (like security notifications)

how do we make the system auditable? lets say an action requires approvals. someone proposes that action, then an admin makes the action require no approval. the old approval requirement should still be visible in the audit log, and still require approvals even though the current ruleset no longer mandates it.

## Cases

- A user posts a news update in the app/game feed, as themselves.
- A user posts a news update in the app/game feed, as an organization they belong to.
