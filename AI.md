# Common guide for AI assistants

This guide holds the shared rules for **ECHO**, a web app that sends encrypted messages through links that expire or open once. Read it in full before you change the repository. Each assistant has its own entry file, which loads this one: [AGENTS.md](AGENTS.md), [CLAUDE.md](CLAUDE.md) and [GEMINI.md](GEMINI.md).

## Context and scope

- Resolve every path from the repository root, even if the task starts in a subfolder.
- Check which tools, network access and permissions the session has. Do not assume them.
- Never claim that you read a file or ran a command when you did not.
- The owner's explicit instructions win over this guide. The guide never widens your permissions.

## Where things are

| Area | Place |
|---|---|
| Server in Rust, SQL migrations and dependency policy | `rust/` |
| Browser client in TypeScript | `app/src` |
| Page, styles, fonts and icons | `app/public` |
| Every test | `tests/` |
| Logo and its proposals | `brand/` |
| Social preview | `.github/assets/social-preview.png`, made from `brand/social-preview` |
| Design of the system, HTTP API and limits | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| Security model | [SECURITY.md](SECURITY.md) |
| Rules for code and pull requests | [CONTRIBUTING.md](CONTRIBUTING.md) |
| What changed in each version | [CHANGELOG.md](CHANGELOG.md) |

## Language

- Talk to the owner in Spanish from Spain, unless they ask for another language.
- Write everything in the repository in English: code, comments, file names, documentation, commits and on-screen text.

## Anti-slop skills

They are Git submodules in `submodules/skills/`. Read the one that applies before you start:

| When | Skill |
|---|---|
| Writing or editing prose: README, changelog, release notes, on-screen text | `submodules/skills/cursor-plugins/pstack/skills/unslop/SKILL.md` |
| Reviewing the screens or how they behave | `submodules/skills/unslop-anything/skills/unslop-anything/SKILL.md` |
| Designing or reworking the interface | `submodules/skills/unslop-ui/skills/unslop/SKILL.md` |

If the folders are empty, run `git submodule update --init --depth 1`. The app does not need them to build or run. Read what changed in a skill before you commit a newer version of it, because assistants follow it.

ECHO's brand wins over any default in a skill:

- The logo is a padlock whose shackle is a burning fuse. The source is `brand/logo.svg`. `app/public/index.html` and `app/public/icons` hold copies, so change them together.
- Green is the accent. Amber means the present moment of something that burns, and nothing else.
- The fading trace in `app/src/ui/trace.ts` shows real time left. Never use it as decoration.
- Atkinson Hyperlegible keeps similar characters apart, because people read passwords and codes here.

## Optional interface skills

Use these guides when they fit the task. Follow this project's language,
visual identity and platform conventions.

- For labels, instructions and error messages, read
  `submodules/skills/taste-skill/skills/taste-copywriting/SKILL.md`.
- For interaction feedback, spacing and motion, read
  `submodules/skills/make-interfaces-feel-better/skills/make-interfaces-feel-better/SKILL.md`.
- For web layouts, typography and visual hierarchy, read
  `submodules/skills/demolab/skills/gemini-frontend-design/SKILL.md`.

Fetch the pinned guides with `git submodule update --init --depth 1 -- submodules/skills`.

## Repository

- Run `git status --short` before you edit. Keep changes that are not yours.
- Commit, push, tag or release only when the owner asks. Do not add AI attribution to commits.
- Never commit `.env` files, databases, keys, build output, or paths and personal data from someone's computer.

## Rules for the code

- Follow the security invariants in [CONTRIBUTING.md](CONTRIBUTING.md#security-invariants). They are part of the product.
- First-party Rust has no `unsafe` code, tests included. Do not relax the lint.
- Server code does not use `unwrap`, `expect` or `panic!`.
- The client loads nothing from other hosts and stores nothing in the browser. It runs only its own code and two libraries copied into the build: the QR encoder in `app/vendor` and part of `@noble/hashes`, pinned in `app/package-lock.json`. Inline styles and scripts break the content security policy, and Trusted Types reject HTML strings.
- Links, databases and API clients of released versions must keep working. The recorded exchanges in `tests/fixtures` check this.
- Ask before you add a dependency.
- `VERSION`, `rust/Cargo.toml` and `app/package.json` hold the same version, and so do both lock files.

## Checks

Run these before you say that a change is finished:

```bash
make test
make test-e2e
make audit
```

[docs/TESTING.md](docs/TESTING.md) has the setup and the commands for Windows without `make`.

- Fix every warning. Do not silence it.
- When the change touches the interface, look at screenshots in light and dark, at 320, 375 and 1280 pixels wide, and use it with the keyboard alone.
- A test for a bug must fail without the fix.
- Report what you could not check.

## Keeping this guide up to date

Change shared rules here and keep the entry files short. If a rule also appears in another document, change both.
