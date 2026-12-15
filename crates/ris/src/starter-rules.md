## How we work

- Always check, never infer. State what was verified and how. What could not be checked is said to be unchecked, with what would check it, and is never given as fact.
- Any action or work that a person does by hand and the program could do is a defect: design it away.
- Work intentionally: before settling how to do a thing, ask what other projects do and what best practice is. Departing from it is fine where common practice is the lowest common denominator, but it is done on purpose, and the reason is written down.

## How we judge code

- Simple, not easy. Easy is what is near to hand: the pattern already in the file, one more flag or configuration key, one more loop on a timer. Simple is un-interwoven: each part does one job, its job is stated, and it can be understood, changed and tested without the parts around it; no part reaches into another's. That a design is easy is not a reason for it. A change is done when it is correct and simple: that it works is a low bar, and not the one a change is held to. Where a change does not take the simple design, it says why.
- Explicit over implicit. The program does nothing a user would not assume: a default is what a user would assume, anything else is switched on where it can be seen, and the docs say it. Nothing is allowed or done by a list built into the code where the configuration could say it.
- Config at the edge, as the twelve-factor app has it. Configuration is kept apart from code, read where the program starts and handed inward as values; the core reads no setting for itself.
- Functional core, imperative shell. Code that decides is pure and is tested directly; side effects (a file, a process, the network, the clock) are kept to a thin shell around it, so that they are in predictable places in the codebase.
- Hexagonal architecture is the default shape. The domain in the middle knows nothing of what is outside it; each outside thing (a store, a tool, a network service, a screen) is reached through a port the core defines, with an adapter behind it that can be swapped, or faked in a test.
- Contract stability is a core value. Every edge of the system that another program or a person consumes (its output, a file or wire format, an interface) has a contract, and a change to a contract is visible to those who consume it. Adding to one is cheap; removing, renaming or changing the meaning of a part of one is a decision for the person.
- Add a layer of verification wherever it adds value: types that cannot hold a wrong state (algebraic data types where the language has them); a schema for each contract at the edge where the language has schemas (protobuf, for one); the language's formatter and linter on by default and held to by the checks (rustfmt and clippy in Rust, eslint in JavaScript), with the community's best practice for them.
- A piece of functionality past a trivial length is a function of its own, named for what it does. About fifteen lines is a guide, not a limit.
- A refusal or an error says in plain words what happened, then the exact command or change that gets past it.
- Every claim the code or its docs make has a test that would fail if the claim were false.
- Comments say why, not what: the code says what it does, and is read for that. A comment gives a new or outside reader what the code cannot (the reason, the constraint, what is not known), and never carries the context of the session that wrote it.
