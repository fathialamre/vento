# Contributing to Vento

Thanks for wanting to help. Vento is a small project, still in beta, and every
bug report, translation and pull request makes a real difference.

## Ways to help

- **Try it and tell us what breaks.** Open a
  [bug report](https://github.com/fathialamre/vento/issues/new?template=bug_report.yml)
  with your system and the steps that show the problem.
- **Ask for something.** A
  [feature request](https://github.com/fathialamre/vento/issues/new?template=feature_request.yml)
  that says what you were trying to do helps more than one that names a button.
- **Translate.** Vento speaks eight languages. Reading one you know well and
  fixing what sounds wrong is one of the most useful things you can do; adding a
  new language is described in [lang/README.md](lang/README.md).
- **Write code.** Issues marked
  [`good first issue`](https://github.com/fathialamre/vento/labels/good%20first%20issue)
  are small and self-contained. Linux and Windows help is especially welcome.

## Before you start on code

For anything bigger than a small fix, open an issue (or comment on one) first,
so we can agree on the shape before you spend time on it. Say on the issue that
you are taking it, so two people don't do the same work.

## Building

[BUILDING.md](BUILDING.md) has everything: what you need, how to run Vento from
source, how the code is laid out, and how to build on Linux and Windows. In short:

```sh
git clone https://github.com/fathialamre/vento.git
cd vento
cargo run -p vento --release
```

Quit any other copy of Vento first, so two wheels don't open at once.

## Making a change

- **Keep `vento-core` free of the system.** Logic that can be tested without
  the operating system goes in `crates/vento-core`, with unit tests. Anything
  that talks to macOS, Linux or Windows goes through the `Platform` trait in
  `crates/vento-platform`.
- **Add a test** for a fix or a rule you add, where one can be written.
- **Text people see** is marked for translation: `@tr("…")` in `.slint` files,
  `tr("…")` in Rust. After adding or changing such text, run
  `VENTO_UPDATE_POT=1 cargo test -p vento --test translations`: it adds the new
  entries to every `lang/*/LC_MESSAGES/vento.po` with an empty translation. Fill
  in the languages you know; for the others, copy the English into the entry and
  say so in the pull request, and a translator will finish it (an empty entry
  fails the tests).
- **A change people will notice** gets a line under `## [Unreleased]` in
  `CHANGELOG.md`, starting with the feature's key (`Wheel:`, `Pocket:`, … the
  list is at the top of the file). Add the same line, with the same key, to
  `CHANGELOG.ar.md`; English there is fine, it will be translated.
- **Run the checks** CI runs, before you push:

  ```sh
  cargo fmt --all --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  ```

## Pull requests

- One change per pull request, on its own branch.
- Say what it changes and why, and how you tried it. A screenshot or a short
  recording helps a lot for anything you can see.
- Say which systems you tried it on. If you could only try macOS, that is fine;
  just say so.
- Run your change yourself before you send it. Using an AI tool to help is
  fine, but you are the one answering for the change: read every line of it,
  and say how you tried it. Pull requests that were never run, or that look
  generated without a human going over them, are closed.
- Translations are reviewed by people who speak the language. If you don't,
  leave the translation issues to someone who does.

## Code of conduct

Be kind and assume good intent. Harassment or personal attacks of any kind are
not welcome here, and the maintainers may remove comments, issues or pull
requests that cross that line.

## License

Vento is under the [GPL-3.0](LICENSE). By sending a pull request you agree that
your contribution is shared under the same licence.
