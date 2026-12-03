---
title: The marketplace
description: A curated list of repositories, changed by pull request, with no service behind it.
---

<span class="pill pill--boarding">boarding</span> &nbsp; curated list landed. Downloads are task P4.6-4

The marketplace is a file in this repository: [`marketplace/index.toml`](https://github.com/skamansam/acpilot/blob/main/marketplace/index.toml).
It lists extension repositories that a human reviewed. There is no account
system, no upload endpoint, and no crawl. Nothing runs on your machine just
because you opened the list.

Wanting an extension that does not exist yet is a different page.
[Planned extensions](../planned/) tracks what we intend to build and what each one
waits on. This page stays what is installable today.

## Adding your extension

1. Publish the extension somewhere public, with a licence.
2. Check that `acpilot ext add --from <checkout>` succeeds. That command runs the
   same loader the product uses: namespaced ids, contribution paths that stay
   inside the directory, and no install-time script.
3. Open a pull request that adds an entry: `id`, `repo`, `path` (the directory
   containing `extension.toml`), `description`, `publisher`.

The review is the supply chain. A list that anyone can append to without a
review is a list of strangers' code with a "trusted" badge drawn on it.

## Installing from a listing

`acpilot ext add <id>` installs the newest version the signed index lists.
`acpilot ext add --from <dir>` installs a directory instead, for a pack that is
not listed yet:

```bash
git clone https://github.com/you/acpilot-pack /tmp/acpilot-pack
acpilot ext add --from /tmp/acpilot-pack/pack --activate work
```

The store still hashes it and records the checksum. `ext verify --all` runs the
same check either way.

## Other editors

- **TextMate, VS Code and Zed themes** already import. `acpilot ext import-theme
  --from Dracula.tmTheme --id you.dracula` converts a plist, `--from
  Night-Owl-color-theme.json` converts a VS Code JSON theme, and `--from
  one.json` converts a Zed theme family. Every variant installs, so a dark and a
  light half arrive as `<id>.<name>`. A `themes/` folder imports in one command,
  with each file under `<id>.<file name>`. All of them inherit everything they do
  not define from the built-in theme with the same appearance, and report any
  pair below WCAG AA.
- **Zed and VS Code extensions are future work.** Zed's marketplace serves
  extensions and runs code extensions as WASM with a host API. VS Code's are
  node. A theme file is data, which is why it imports today. A code extension
  would need its declarative parts translated or a runtime grown. That is the
  decision ADR 0003 recorded rather than half-building. The curated list makes a
  translation layer reviewable when it happens.

<Aside type="note" title="Why not a marketplace service">
A registry is hosting, moderation, accounts, and a compromise plan. A repository
is review, history, and `git revert`. For a list of a few dozen packs, the second
one is cheaper and easier to audit. When the signed index arrives, it is still a
static document, not a service.
</Aside>
