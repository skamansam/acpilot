# Changelog

Every released version, newest first, with the commits that made it. The text is
generated from the history by `scripts/changelog.sh`, so edit a commit message
rather than this file. The project keeps no hand-written version of it: a release
publishes the same section through `git cliff`.

## 0.2.21 — 2026-12-06

### Documentation

- record the P12-6 review with the code behind it ([f49de2d](https://github.com/skamansam/acpilot/commit/f49de2dc39e47b2d880156278267043943d3bbea))

## 0.2.20 — 2026-12-06

### Added

- sign the tag a release publishes under ([8fb0032](https://github.com/skamansam/acpilot/commit/8fb0032d16d39783cf443a832ab13c06a322cec8))

### Fixed

- verify the tag with the key that signed it ([3a7858a](https://github.com/skamansam/acpilot/commit/3a7858ae7fb9ac523a0dfdf722d46d03bd418362))

## 0.2.19 — 2026-12-06

### Added

- adopt the layout a build from before profiles left behind ([d4cba6f](https://github.com/skamansam/acpilot/commit/d4cba6f6e68b9b3697364bb36d2f5d7cdf766f59))

### Fixed

- move the database as one unit, and the 0.2.4 transcripts too ([e5be7cf](https://github.com/skamansam/acpilot/commit/e5be7cfffeadaa6d2f207dae999394b5d68baff1))

## 0.2.18 — 2026-12-05

### Added

- generate the changelog and the release notes from git-cliff ([b356561](https://github.com/skamansam/acpilot/commit/b35656125ff8b8d1ac341a55325879722e75d58d))

### Build and chores

- bump wasmtime to 48.0.11 for RUSTSEC-2026-0633..-0642 ([03287f6](https://github.com/skamansam/acpilot/commit/03287f6ae5bbcf5d9a1e8f1581519e10a36a5104))

### Continuous integration

- check the release artifact set before publish ([49a8b9c](https://github.com/skamansam/acpilot/commit/49a8b9cd9bc3511de35f13de85eb06db10980427))
- check the release artifact set before publish ([839830c](https://github.com/skamansam/acpilot/commit/839830c12893ae6658bb56521504cf6ce54f7c3a))
- lint the prose a change adds, not whole files ([96334b5](https://github.com/skamansam/acpilot/commit/96334b5b27b010d3be4c47663e3f9a4df6c3d620))

### Documentation

- check route mentions on every page, at commit time ([0a4bcf9](https://github.com/skamansam/acpilot/commit/0a4bcf9269b272b11d267b3240201c810b405edd))
- point the bundle map at the routes the site builds ([4e1041f](https://github.com/skamansam/acpilot/commit/4e1041f0b63d4b3d7675e5e832fd3d9f2fd8c193))
- copy the records into the OKF bundle and repoint the repository ([5824577](https://github.com/skamansam/acpilot/commit/5824577282603a27b3a0559495599d1236dc41b5))
- drop a semicolon from the decision index ([b8ccfa9](https://github.com/skamansam/acpilot/commit/b8ccfa9d689f1de4eeadec7a8118fc51de16eac8))
- copy the API and the git workflow into the bundle ([65e96b1](https://github.com/skamansam/acpilot/commit/65e96b1695a530f29454b9aee203ac44a88946de))

### Fixed

- report every line a finding affects, from the revision it lints ([7c73ce6](https://github.com/skamansam/acpilot/commit/7c73ce6d1e28db2c91e6e7fde1dc1f952f68f6a8))
- diff the working tree so the ranges and the text agree ([69780fe](https://github.com/skamansam/acpilot/commit/69780fe0d7b381e0229f066c273fa6f8f6c9274f))
- read a route claim wherever the page writes it ([a7d4d5c](https://github.com/skamansam/acpilot/commit/a7d4d5c07f80456bc62be98fa34483d7c5b2427b))
- skip a merge by its parents, and refuse a published tag ([0c8f585](https://github.com/skamansam/acpilot/commit/0c8f5857bec661de94251ecc4d4527f7dc1b5d10))
- read the install marker wherever dist puts it ([05b989c](https://github.com/skamansam/acpilot/commit/05b989c68280a4288e3afb8bd920d99ec7bf70fd))

## 0.2.17 — 2026-12-05

### Documentation

- align the remaining pages and check the facts in CI ([168cca0](https://github.com/skamansam/acpilot/commit/168cca0360b7dee32a6297d83a61fb3604d0253b))

## 0.2.16 — 2026-12-04

### Documentation

- align the manual on phase state and served routes ([f958bee](https://github.com/skamansam/acpilot/commit/f958beec8a1925e503dd023209d7f53ef34dcd9e))

## 0.2.15 — 2026-12-04

### Documentation

- add the page template and reshape the longest pages ([888b5a9](https://github.com/skamansam/acpilot/commit/888b5a915d6cc711ce2b74fda0ba90bc7982c1da))
- reshape the remaining site pages to the Diátaxis rules ([c52a282](https://github.com/skamansam/acpilot/commit/c52a282b00a9ee6b3fca16614e21442d7894a6ca))

## 0.2.14 — 2026-12-04

### Changes

- verify the PowerShell installer's archive and record the audit ([53a9c96](https://github.com/skamansam/acpilot/commit/53a9c969b6de453e4932901b580019cdc0b7d51a))

### Documentation

- record the truncated release download and its ranged workaround ([f129a61](https://github.com/skamansam/acpilot/commit/f129a61ddbc1f53e4d1ca225fccb5502feba7cf3))
- record the v0.2.13 asset and formula audit ([7f5e015](https://github.com/skamansam/acpilot/commit/7f5e0156164ac17ef23b3b6bb322014d9bab7bf1))
- adopt the documentation-writer skill and reshape the status page ([cece6b5](https://github.com/skamansam/acpilot/commit/cece6b5b06a8219b779854a45ded3a7712c21655))

## 0.2.13 — 2026-12-03

### Documentation

- record the cancelled v0.2.11 release run as a runner flake ([9278815](https://github.com/skamansam/acpilot/commit/927881539343f0b44de3b237e41100537552b7e8))

## 0.2.12 — 2026-12-03

### Changes

- require an existing profile and quiet package import warnings ([a52e05c](https://github.com/skamansam/acpilot/commit/a52e05cc9c9739ac5e865771bb0c86c61b09ace5))

## 0.2.11 — 2026-12-03

### Changes

- take a purged profile's keyring entries with it ([f991c27](https://github.com/skamansam/acpilot/commit/f991c27dfae8e0e8c3d08f4c357fa2162beaea1e))

## 0.2.10 — 2026-12-03

### Added

- snippet completion, choice stops, and a quiet closed pipe ([ab78f14](https://github.com/skamansam/acpilot/commit/ab78f14a804c36f9afe8ac1e07b194ea304dbdf3))
- import a VS Code JSON theme beside the TextMate plist ([bc8da8a](https://github.com/skamansam/acpilot/commit/bc8da8ab64da17cbc336f282571e87aea30ac51a))
- import a VS Code theme folder through its package.json ([c2df956](https://github.com/skamansam/acpilot/commit/c2df95616bfb56104584aa1d3af99da991bf2f33))

### Build and chores

- start Phase 4.6: Mod shop ([24ced7f](https://github.com/skamansam/acpilot/commit/24ced7f757118c9e8f335d82e189dd32c85a25f5))
- clear STE findings, pack theme gap, and empty snippet pickers ([c9ac560](https://github.com/skamansam/acpilot/commit/c9ac5608457958d7d2aa511c4a57db0c0295c36b))

### Changes

- [4.6.1] Sign the marketplace index (#64) (#376) ([0e19717](https://github.com/skamansam/acpilot/commit/0e1971761ff9eedd61a87dd58de771f03df0503f))
- [4.6.8] Grammar loading, verified and closed (#68) (#380) ([929caf8](https://github.com/skamansam/acpilot/commit/929caf875a98fbed91b9d73a47a43e26e1971c18))
- use a package's uiTheme as an appearance hint ([cd5362f](https://github.com/skamansam/acpilot/commit/cd5362fefc9fd0612cff6a7f096fe05ecc3f8d0b))
- follow a theme's tokenColors file ([f12d5c1](https://github.com/skamansam/acpilot/commit/f12d5c188a0950e48c2f6ab944fb81f7461e0cfa))
- follow nested syntax files and import Zed themes ([45be21c](https://github.com/skamansam/acpilot/commit/45be21c675921569fd3f82eb3630add7f6936fbe))
- import every theme in a Zed theme folder ([de633e1](https://github.com/skamansam/acpilot/commit/de633e12a0a34f86d5bd0f8234fe9c5dfd6f4c79))
- import .tmTheme files from a folder and report the skips ([470e53c](https://github.com/skamansam/acpilot/commit/470e53c0f115c14f3f2953416f24b98af144c897))
- import a folder's syntax file once, and name what a package leaves out ([3225fdc](https://github.com/skamansam/acpilot/commit/3225fdc79d75ff378c445728b9413d2e7d5cc756))
- assert the package warning without a path separator ([6fd0423](https://github.com/skamansam/acpilot/commit/6fd042369bbef387a31a82d508052397c3f22862))

### Continuous integration

- run the macOS check on the Intel runner ([aa769c6](https://github.com/skamansam/acpilot/commit/aa769c6237ebb140747b26e16c38902faf2b4149))

### Documentation

- tick P4.6-7, presets that point at programs (#379) ([9365c37](https://github.com/skamansam/acpilot/commit/9365c37901a29a189eb8f578e4eccea330432798))
- close snippets and keymap layers, formats documented (#382) ([154ad6e](https://github.com/skamansam/acpilot/commit/154ad6ebf538a573ff2e064ce97a7c0b3bd7a64b))

### Fixed

- keep the extension store inside ACPILOT_HOME ([153176f](https://github.com/skamansam/acpilot/commit/153176fe026cc6dea5ada925d3f6a503470cbae3))

### Tests

- search markers only where the caller says (#381) ([ee34a0f](https://github.com/skamansam/acpilot/commit/ee34a0f48133f5dc69768c71ecf3033782e8c358))
- prove the DoD from a signed index and a portable launch ([994a32b](https://github.com/skamansam/acpilot/commit/994a32b018d2566e38d477ab9f22561377881d31))

## 0.2.9 — 2026-11-30

### Added

- build all seven declared targets ([34ba185](https://github.com/skamansam/acpilot/commit/34ba1851b8cb55452d1544efde3accf81169bdae))

## 0.2.8 — 2026-11-29

### Added

- deliver and select skills for an external agent ([faba2d2](https://github.com/skamansam/acpilot/commit/faba2d2cf8ccc1ced0e78ee7f8ffc12910912221))

### Build and chores

- start Phase 4.5: Models ([9b999d2](https://github.com/skamansam/acpilot/commit/9b999d2c35273af7d0b5160141a9cf0cdde55ebc))

### Changes

- give an installed copy a marker, and make the shell installer hash its download ([f8146e4](https://github.com/skamansam/acpilot/commit/f8146e408b2d6af1b5bdc1bc84cf4fe52df730eb))
- wait for the account store, so a cold start does not read as a 401 ([090fa2c](https://github.com/skamansam/acpilot/commit/090fa2c87b7d523083a8444d68a336786e67d838))
- retry a busy account store instead of answering 401 ([42d558c](https://github.com/skamansam/acpilot/commit/42d558c9baa4e58915101790efbfbe663637cb29))

### Continuous integration

- warn a month before a release credential runs out ([af598fc](https://github.com/skamansam/acpilot/commit/af598fc4a074d27ba63a761de215b5af1cf6cea5))
- force a phase PR and a stacked ticket PR ([f42d5b9](https://github.com/skamansam/acpilot/commit/f42d5b917085cd9ee7e309e834b45254e98fcb5a))
- check the guide's phase and item shapes ([ab88a63](https://github.com/skamansam/acpilot/commit/ab88a632e4c8e77505f4cbf74d40dac4d442f478))
- allow a phase with no open item ([862a0c2](https://github.com/skamansam/acpilot/commit/862a0c2732eaeb46f6e416c22def7e094d062bda))
- require an item issue to sit under its phase issue ([ffe7ab8](https://github.com/skamansam/acpilot/commit/ffe7ab865609bb0f43c5098bf3f12397c8deca66))

### Documentation

- record the v0.2.7 release and what the installer left out ([dc1e2c0](https://github.com/skamansam/acpilot/commit/dc1e2c0220f178a0fc95defa5d92170211073c3c))
- land a phase stack on main in one merge ([bb405db](https://github.com/skamansam/acpilot/commit/bb405db939731855b775449d3c8b390f908247fa))
- adopt the phase and item workflow guide ([5ec99d6](https://github.com/skamansam/acpilot/commit/5ec99d66125d2aa68480a701b1c67902727fab26))
- quote the branch-deletion setting name ([76dd33f](https://github.com/skamansam/acpilot/commit/76dd33f36814225c896f08d3015b0843e9ff826f))
- split two long sentences about the phase guard ([c0c7f23](https://github.com/skamansam/acpilot/commit/c0c7f23ce534defae61bebdea493b9dbebf801ef))
- number a phase branch by its whole phase ([83181dc](https://github.com/skamansam/acpilot/commit/83181dc8b8d2797bcddac626eb761e9b0052b7fc))
- let a phase number carry a decimal part ([a56533b](https://github.com/skamansam/acpilot/commit/a56533b5f9cc1f0268fdb247cee39da8b5876554))
- record both Devin rounds on the review fixes ([a2bdd49](https://github.com/skamansam/acpilot/commit/a2bdd4982ac96148783e36a4f9274943c36d039e))
- record the third Devin round on the review fixes ([4c5e28e](https://github.com/skamansam/acpilot/commit/4c5e28ec5d9612907850365b0dcceadf3f46ff11))
- keep the release paragraph inside the prose gate ([b2c271c](https://github.com/skamansam/acpilot/commit/b2c271c1c28bd0a81e86964dc303ee86933c8730))

### Fixed

- let history-check pass a merge whose side changed nothing ([c93030c](https://github.com/skamansam/acpilot/commit/c93030ce2f2c52648ce75094f7abcf34f270327b))
- keep valid skills and ask which agent starts ([d861a37](https://github.com/skamansam/acpilot/commit/d861a37efa196c73d391b276e501cc78c66c3a15))
- keep valid recipe skills and recognise the recipe agent ([f386485](https://github.com/skamansam/acpilot/commit/f386485c954377b7a85d108a0a354d554f262848))
- answer the permission card before the terminal ([8b176e2](https://github.com/skamansam/acpilot/commit/8b176e2c8068f6893f57dd795cf5a8c305cdf4a4))
- keep the review reachable over the card and its pickers ([f5bf079](https://github.com/skamansam/acpilot/commit/f5bf079e3ef361000084346906045083658756b2))
- take curve25519-dalek 5.1.0 for RUSTSEC-2026-0620 ([d952c62](https://github.com/skamansam/acpilot/commit/d952c62bbae4b88068d9d47aa418ed190a0af79a))
- ship dist's manifest so installers carry checksums ([3fdf319](https://github.com/skamansam/acpilot/commit/3fdf319113b893a6220faff186bfbeaecaa04db3))
- give each archive one authoritative checksum ([87ffd9d](https://github.com/skamansam/acpilot/commit/87ffd9d2a570f3f9b1d8dcea701792c45dda4aed))

## 0.2.7 — 2026-11-24

### Added

- load recipes, and keep the last good set when a save is bad ([847c284](https://github.com/skamansam/acpilot/commit/847c28447ffbb97ca331a77231b57a18cebb4475))
- assemble a prompt from a budget split and a corpus selection ([2e83843](https://github.com/skamansam/acpilot/commit/2e83843610a172ff2944af64d09b61df1cc2a2f5))
- record every run in an append-only log that pages and replays ([246d8cf](https://github.com/skamansam/acpilot/commit/246d8cf3c9d69c3f026ec18ce759f570b21a0973))
- run a recipe as an ACP agent ([b7f0359](https://github.com/skamansam/acpilot/commit/b7f03591636de1df3361023be3ce3cf6f1daf13d))

### Changes

- serve recipes, models and streamed runs ([4ee50d4](https://github.com/skamansam/acpilot/commit/4ee50d4ae1372f316b4aec06df0ae45e6f8e598e))
- regenerate the OpenAPI client for the model routes ([4b17224](https://github.com/skamansam/acpilot/commit/4b1722444401805f5bdc52340a79f4567ca10e21))
- add the model lab page and serve a run's record ([8112e71](https://github.com/skamansam/acpilot/commit/8112e71081d9a79858bcb0fc70367306c69373b0))
- promote a recipe into agents.toml, and reverse it with agents rm ([e6e5a75](https://github.com/skamansam/acpilot/commit/e6e5a753ff19f4a87b970fdc8decf39c482f5c77))
- serve ACP over stdio so a local driver can prompt this daemon ([6e2a6ce](https://github.com/skamansam/acpilot/commit/6e2a6ceb77c6caabb5a859647fa0de249fa4116e))
- compare canonical paths and hand the fixture a literal command ([012b0ad](https://github.com/skamansam/acpilot/commit/012b0adb746f63ed4cf5dbf1857a34ae1b7ad342))
- hand the fixture a slash-normalised path ([7036796](https://github.com/skamansam/acpilot/commit/70367963c16681502633ea89326a111599332004))
- slash-normalise the command line the test spawns ([d2689ba](https://github.com/skamansam/acpilot/commit/d2689ba8a171a467df866993fd0d62544dffe115))
- model tests: freeze the chat bodies both dialects send ([847e3ae](https://github.com/skamansam/acpilot/commit/847e3aeb40beb27c055b222d7676f7c960583d3d))
- stream answers as the provider produces them ([c1b033c](https://github.com/skamansam/acpilot/commit/c1b033c868c51a1a51913f62be845a068dfb87ea))
- serve ACP over HTTP for paired drivers ([dc11e44](https://github.com/skamansam/acpilot/commit/dc11e44c2656cf4237bdd29015252d1b2354dcb5))
- regenerate the API client for the bridge routes ([a250a44](https://github.com/skamansam/acpilot/commit/a250a44e2fe122fe9cab4a99e54e4c623b79cebd))
- replay a recorded run, and run a recipe from the CLI ([ec79535](https://github.com/skamansam/acpilot/commit/ec7953544199ef064120eefea69c97c95aac8dd6))
- ask a stream for its token counts, and fix the LM Studio test ([d124caa](https://github.com/skamansam/acpilot/commit/d124caa75d0e51fb6b99245c402414d2c5ca650e))
- keep a model's reasoning instead of dropping it ([78c7b89](https://github.com/skamansam/acpilot/commit/78c7b89100f34b246aaf3468af63132598264a3a))
- show thinking in the session transcript, the CLI and a live run ([828e7b7](https://github.com/skamansam/acpilot/commit/828e7b7d8f75a40486b5ed1b2e3388accd73392b))
- pin the recipes-run stream split with a test ([0fbb7d2](https://github.com/skamansam/acpilot/commit/0fbb7d2a4ec209781ab3cb3596bae88e8cce1cb7))
- fold a long thought like a tool call ([62f43bd](https://github.com/skamansam/acpilot/commit/62f43bd6d5975cd4d4ec69c6ef0542f469c13e77))
- fail a silent stream as stalled instead of waiting it out ([fe796df](https://github.com/skamansam/acpilot/commit/fe796df68564735faaf2d16e7d58b9fdbcf3e6f3))
- send a driver the tool calls, plan and mode changes ([612cb2a](https://github.com/skamansam/acpilot/commit/612cb2a25fb4c9a5e08249b496694f6c4fdbf18a))
- list providers and read the balance OpenRouter reports ([478f4c8](https://github.com/skamansam/acpilot/commit/478f4c869747ace6b1877896e97aaf6607b0691f))
- Let a copy of acpilot replace itself, and say who owns the copy that may not ([8182ce4](https://github.com/skamansam/acpilot/commit/8182ce45730f1174a098be16d5a62709f003d247))
- Let a keg say `brew`, and let `acpilot update` fetch the release itself ([fb4a4aa](https://github.com/skamansam/acpilot/commit/fb4a4aa1a2878272458a5951c63f8b6623c61f94))
- Point the API reference at the update page through the site's base ([6cd06a6](https://github.com/skamansam/acpilot/commit/6cd06a61ce42cfebc60f9a157e90e1cf93f6c603))
- Commit the API document the build already serves ([95de5f1](https://github.com/skamansam/acpilot/commit/95de5f18177f216d3fe6dd99295199ca1e6fbbcb))
- Regenerate the web types from the document that was just committed ([ce6bfd8](https://github.com/skamansam/acpilot/commit/ce6bfd8d69d30124df7017e0c3d50504b319eeff))
- Only mark the formula lines that install a file ([cdf2dbb](https://github.com/skamansam/acpilot/commit/cdf2dbb76b69523ce48e1f7071cff5e9b3bb2d30))
- A release is cargo-dist's artifacts, and every checksum is signed ([96620a9](https://github.com/skamansam/acpilot/commit/96620a958efa05b52728865d7e82bf4aaab06236))
- Record the release signing key, now that the repository has one. ([1e0961f](https://github.com/skamansam/acpilot/commit/1e0961f59fb8dbf3881fc04e4c0f2ec3565abf94))
- Install the generated formula with Homebrew before a release ships. ([8e88252](https://github.com/skamansam/acpilot/commit/8e88252bc8efd2e624b15ebf68e0088f26eca4bb))
- Publish the generated formulae to the Homebrew tap. ([6e2420f](https://github.com/skamansam/acpilot/commit/6e2420f4cd8eb29b2fa76db7806244690c608e21))
- Plan a document's history as a timeline the editor can replay. ([c6fcb50](https://github.com/skamansam/acpilot/commit/c6fcb500f1da2f59940281fb90622788efe39997))
- Only the recipe that installs the client says `brew`. ([dd8eb73](https://github.com/skamansam/acpilot/commit/dd8eb73022a06af9d7f1d54cb044968350db3d15))
- Let a signed list say which extension archive to trust. ([93c6c56](https://github.com/skamansam/acpilot/commit/93c6c56e08d02a802f19975f82814dfab3d9e680))
- Serve installed extensions and resolved themes over HTTP. ([696536c](https://github.com/skamansam/acpilot/commit/696536c6962476c8918512cb79047424787f0d4f))
- Regenerate the web client and keep loopback downloads off a proxy. ([86837b6](https://github.com/skamansam/acpilot/commit/86837b69c0ea853fea54d66412c94b76149c2d1b))
- Serve agents an activated extension contributes, naming the pack ([cb8dfb4](https://github.com/skamansam/acpilot/commit/cb8dfb4cc47daf1edf4cbbcf266953c65b0951f8))
- Point the extension roster test at the shared mock agent ([2ad30d0](https://github.com/skamansam/acpilot/commit/2ad30d082b05586a99f7ffc3626061048af116f9))
- Link a checkout when ext add --from names one ([8c24b91](https://github.com/skamansam/acpilot/commit/8c24b91cc8ce1d521ff99fe0cbaf2ed91ec9f12c))
- Let the desktop draw themes the daemon resolved, in every window ([7676668](https://github.com/skamansam/acpilot/commit/76766687e7b050f6493af462a2407caea5bc17fc))
- Let an activated pack's language servers replace the build's rows ([87bae98](https://github.com/skamansam/acpilot/commit/87bae98fbe88762ae704529c64a7406dd9fd75e6))
- Let a pack bring its own keys, under the ones you wrote ([49434ba](https://github.com/skamansam/acpilot/commit/49434ba707d5c687e8145ab5cc2f2676625751b5))
- Drop a pack's keys when the pack is dropped ([f94e258](https://github.com/skamansam/acpilot/commit/f94e2585abece95bbc0f322a87e6b64382cc22a6))
- Name the pack on a language-server row ([866649c](https://github.com/skamansam/acpilot/commit/866649c60af4bdafb1e09c7afe28f11ced9a0f08))
- Keep the dead-daemon test's port out of the kernel's hands ([80e4b2e](https://github.com/skamansam/acpilot/commit/80e4b2e7e71211df716c63cfb62dbc0cd33dc948))
- Install and approve an extension in one command ([5bf91fa](https://github.com/skamansam/acpilot/commit/5bf91fa0760fe961807a2cbb2758fb0d227e0b11))
- Bound what a download may unpack to ([a0beeab](https://github.com/skamansam/acpilot/commit/a0beeabeea794db1dc16d18d7dc954ca3c4deeaf))
- Name the capped entry without assuming a separator ([1d656af](https://github.com/skamansam/acpilot/commit/1d656af2a4ea3e6529deac644ce721012e22a564))
- Record the macOS acceptance stall ([9a165d2](https://github.com/skamansam/acpilot/commit/9a165d22562e7477bc1f58d9fddd18f5bc26067e))
- Give every client call in the acceptance test a clock ([2b63646](https://github.com/skamansam/acpilot/commit/2b63646d5dbd7a830d411df7d47a78a403d90e7e))
- Ask before running a command whose bytes changed ([2a5a6ec](https://github.com/skamansam/acpilot/commit/2a5a6ec3e68d3e624972b504b5bb4183bf3d9e4a))
- Plan a measurement for every program's CPU and memory ([114e65d](https://github.com/skamansam/acpilot/commit/114e65d560dce73756faad05db8301f7cfe0659e))
- Make the stream's patience a deadline instead of a per-frame budget ([c85a169](https://github.com/skamansam/acpilot/commit/c85a169a15c0bf71e7d8d1db8f3c5fc7722ce7f5))
- Say which stream read gave up and what the session was doing ([9c247f0](https://github.com/skamansam/acpilot/commit/9c247f0e177d6a8c7b3bd3dfb30e3a5ea10f1516))
- Ask before a language server a pack introduced runs ([30f71ae](https://github.com/skamansam/acpilot/commit/30f71ae0dfee4127ea7c48105a3a6e58159af82a))
- Escape the Windows path the language-server pin test writes ([f229f22](https://github.com/skamansam/acpilot/commit/f229f2259abba90d5bb44282a5560c3e7180c156))
- Widen language routing, refuse a changed server, and measure every program ([994c176](https://github.com/skamansam/acpilot/commit/994c176c26e00e55ed3147d8bc689679942b35a4))
- Hold CPU and memory to the first measurement's budgets in CI ([33c619d](https://github.com/skamansam/acpilot/commit/33c619de510b5d34b78b5192691debd2d05885fe))
- Measure a live stream and a session instead of a page request ([a7be276](https://github.com/skamansam/acpilot/commit/a7be27673d98052e404eb19d719b4df3111fa232))
- Hold the gate to the runner's figures and stop counting a dead process ([7bf88b9](https://github.com/skamansam/acpilot/commit/7bf88b99764369c66e909e75ea5904c16c30c5ce))
- Take the CLI's memory budget from the runner's measurement ([973bed2](https://github.com/skamansam/acpilot/commit/973bed2ba6699e906c95bedb5801260f6f5fdfff))
- Scale thread budgets with the CPU count and measure the server ([45b16c3](https://github.com/skamansam/acpilot/commit/45b16c30fb17d6d46384567c5686f9b450f30b42))
- Take the server's budget from the runner's measurement ([277d701](https://github.com/skamansam/acpilot/commit/277d70140a25474e1866f3c4aad94602713c80aa))
- Measure a turn where it runs and name every budget's source ([852abe0](https://github.com/skamansam/acpilot/commit/852abe004a01be54592f2b07e53aee4323917d8a))
- Take the turn's budget from the runner's measurement ([acc8155](https://github.com/skamansam/acpilot/commit/acc815580ce02ae5fc3c73681174d60802b41636))
- Measure the TUI where it can start: a pseudo-terminal ([c7b9447](https://github.com/skamansam/acpilot/commit/c7b944752eaab435c8120c29a20019fda2db5cb5))
- Take the TUI's budget from the runner's measurement ([b834c61](https://github.com/skamansam/acpilot/commit/b834c61d397ad4cdb9f73ba37c1b186803d72dfa))
- Stop reusing a parse tree that contains an error ([4e755f2](https://github.com/skamansam/acpilot/commit/4e755f2e741100ab2acfb964aa8fb7c2c8666e98))
- Record the flaky macOS recipes 404 while the log still exists ([43d36ce](https://github.com/skamansam/acpilot/commit/43d36ce2778e1d40f0936033c68121aa0509603c))
- Read the request body in the CLI's fake daemon before answering ([4a79744](https://github.com/skamansam/acpilot/commit/4a7974496a74918803882f6bb5d51bda5973d042))
- Make the CLI fake loud about routes and share its request reader ([a9f2a86](https://github.com/skamansam/acpilot/commit/a9f2a86ec3f8300d1999b779833682fe3adf9c70))
- Make the fake's request reader blocking before it reads ([97a5dd7](https://github.com/skamansam/acpilot/commit/97a5dd7ab31bc01c952ce8692df77f6de759e8e3))
- Document the architecture, session fan-out, and design principles. ([331540d](https://github.com/skamansam/acpilot/commit/331540d2198dded978cb0bfa5a528d31937a7982))
- Record the refined decisions before they reach the code. ([0ffb585](https://github.com/skamansam/acpilot/commit/0ffb5857aaabbd50e80b70daa249442d823b0a9f))
- Decide authentication, language-server installs, and presence. ([e85c27d](https://github.com/skamansam/acpilot/commit/e85c27d69f86598d0cf192714a546284f6cf7c20))
- Build local accounts, the catalog installer, and the relay design. ([34ebb75](https://github.com/skamansam/acpilot/commit/34ebb75f6aa42d61a65b18d100cccf3aea0f961b))
- Finish D5 login and land the first D12 and D22 slices. ([ea2d068](https://github.com/skamansam/acpilot/commit/ea2d06840078225f6c40def78f8df1b92e0124d2))
- Rebuild the embedded page for the login link. ([7021e3e](https://github.com/skamansam/acpilot/commit/7021e3e7fe8bfe5e423aa4f057aca039b62e458b))
- Embed the page built from committed sources. ([8a2938f](https://github.com/skamansam/acpilot/commit/8a2938f3809963a6dd53b954733ef60874565fbb))
- Apply the STE prose rules to documentation and touched comments. ([12e5d0b](https://github.com/skamansam/acpilot/commit/12e5d0b60fce738639ef038873226b9e14ba2e62))
- Show `no grammar` when a file has no grammar. ([fb4ea48](https://github.com/skamansam/acpilot/commit/fb4ea48a039c6d3356a67066a7e0f5bb3196a14a))
- Record why language servers stay on the workspace host. ([e54cf5d](https://github.com/skamansam/acpilot/commit/e54cf5da9d320dab2a00ed4082b95c31d9fd24f1))
- Load extension grammars and keep the editor in step. ([b27774e](https://github.com/skamansam/acpilot/commit/b27774e4bded4139ba1bb03a285a0c576b690a19))
- Test wasm grammar loading with a real fixture. ([fa57ac8](https://github.com/skamansam/acpilot/commit/fa57ac8e23a10e1c3f2f3a170079f08dfdccc89c))
- Insert extension snippets with tab-stop navigation. ([7542e45](https://github.com/skamansam/acpilot/commit/7542e45a2819bf1a926ae66a0bbbf6c9a725a70d))
- Reload extension snippets when the active set changes. ([6449106](https://github.com/skamansam/acpilot/commit/6449106ee21429360c4850026ae578e6237820bf))
- Open a filterable snippet picker from `:snippet`. ([8e53320](https://github.com/skamansam/acpilot/commit/8e5332042cafc72605cd9258d404674fb4af6971))
- Fix the phase branch's checks: format, generated docs, and the url advisory. ([c3056cd](https://github.com/skamansam/acpilot/commit/c3056cd59409c9feafe03ab8a3207a5ec8fc08b9))
- State when a branch can be dropped, and check that its base holds it. ([1c6078d](https://github.com/skamansam/acpilot/commit/1c6078d22c518674ef9b9ceca714bd640d48c696))
- Run the prose gate in a pull request, and ship the tool it runs. ([e1664e0](https://github.com/skamansam/acpilot/commit/e1664e034422262464692dceb7a8dc9a5a12e1c1))
- Make the prose gate a required CI check. ([363a27b](https://github.com/skamansam/acpilot/commit/363a27b97f9d2d10895078e9c2697dd98eff9770))
- Record the file-by-file evidence for retiring the TUI branch. ([a81ce27](https://github.com/skamansam/acpilot/commit/a81ce27d7cd8765b359d29fa38abf098d12c2ffc))

### Continuous integration

- install the SBOM tool in every archive job ([c3cb9c5](https://github.com/skamansam/acpilot/commit/c3cb9c59b9f36199b1385d22e0cb4ba7c9e3fc1a))
- install the Homebrew formulae from a local tap ([87f9413](https://github.com/skamansam/acpilot/commit/87f941339467fc6256583befe6b49d3c60da655c))

### Documentation

- say where the models phase stands ([cbb6753](https://github.com/skamansam/acpilot/commit/cbb6753e90c6559e674624b49e6615806c009ac8))
- tag the platform-specific tickets ([2b22c00](https://github.com/skamansam/acpilot/commit/2b22c00172c2d256daf21489653318e0098692be))
- name the roadmap project as the tracker ([3830db5](https://github.com/skamansam/acpilot/commit/3830db5977a64e719ec418f51cc28e3dfd7c9006))
- make the roadmap project the source of truth ([3ffc97c](https://github.com/skamansam/acpilot/commit/3ffc97cd205287e4c94b0b07295802c2f8847dc3))
- stop claiming no agent has flown ([d3f147f](https://github.com/skamansam/acpilot/commit/d3f147f695dbdffb7b599ce815b1d5a39610c429))
- name the CLI verbs that exist ([b52a3dd](https://github.com/skamansam/acpilot/commit/b52a3dda7fe1941a25c3eb4f03e3203c4a6cb8a1))
- give the README the template's shape ([360fb08](https://github.com/skamansam/acpilot/commit/360fb080a44b80e9e70b98852d9f3def95e54e83))
- record the audit for the stale branches ([ef63d58](https://github.com/skamansam/acpilot/commit/ef63d587e7476e72bbe892af787a1b3e43c39fce))
- record the branch retirement outcome ([7308885](https://github.com/skamansam/acpilot/commit/73088857c5f5d5520f993c0a3bd47ba812d27c9f))
- close the audit note on a single branch ([441206b](https://github.com/skamansam/acpilot/commit/441206b245775dc5816a75a0bdfe72a4b794588a))
- name the actor in the outcome line ([3d12073](https://github.com/skamansam/acpilot/commit/3d120738d5401499306217c8e3d7e8bce1844e48))
- write down how a phase moves ([58fcd32](https://github.com/skamansam/acpilot/commit/58fcd322c20412442667aa719dd59bc0098ab02f))
- say complete rather than done ([03442e1](https://github.com/skamansam/acpilot/commit/03442e1365c9c4da3e013b460c3d9bbbf5c8d90b))

## 0.2.6 — 2026-11-17

### Build and chores

- take russh, astro and the npm lockfiles to their fixed releases ([debfe40](https://github.com/skamansam/acpilot/commit/debfe408ad4adade19282504b4324122460f570e))
- migrate to the ACP 5, rusqlite 0.43 and Starlight 0.43 APIs ([07eb780](https://github.com/skamansam/acpilot/commit/07eb7807cbfd000951a7a40cd233f2d416dc6764))

### Changes

- regenerate the lockfile npm ci can read ([0427ce6](https://github.com/skamansam/acpilot/commit/0427ce644db6261547142a22e47a2ca93fece69f))
- record the optional @emnapi ranges npm ci validates ([879aefc](https://github.com/skamansam/acpilot/commit/879aefcfb1da517d75f01853d5effec7d19fd093))

## 0.2.5 — 2026-11-12

### Added

- a provider is declared, and the daemon asks it what it has ([891c8f5](https://github.com/skamansam/acpilot/commit/891c8f5513f4718b488972f50c4dc4d4046e4c1e))
- providers are declared on disk, and a person can ask them ([11525cf](https://github.com/skamansam/acpilot/commit/11525cf2c68f99df87a84f53de6a583be69b4365))
- a probe answer is remembered, and a token comes from the keyring ([8f2e843](https://github.com/skamansam/acpilot/commit/8f2e8435cf0fa06e6a537ff94b8b51f36cdea7e3))

### Changes

- The TUI gets a shell, a menu a mouse can use, and a theme that can come from the terminal (#296) ([0c57cd6](https://github.com/skamansam/acpilot/commit/0c57cd667be9e4316f2c401ca47ac892deec287c))
- the shell, the menu and the shared theme, rebuilt off main ([0097f58](https://github.com/skamansam/acpilot/commit/0097f58fb64c25038772900e4cc3ae923043e383))
- pin the CI shape that keeps `required checks` off a push ([fdbb53f](https://github.com/skamansam/acpilot/commit/fdbb53f0b622bc8443a66d72c3f976d48d2204e3))

### Continuous integration

- keep the required gate out of a cancelled run ([c4cfc22](https://github.com/skamansam/acpilot/commit/c4cfc22374d2db69ed37a4a8b6e93c4a49d3fd53))
- publish the required gate only for a pull request ([ab18dae](https://github.com/skamansam/acpilot/commit/ab18dae542227635a61832685f6f21b82e7433ed))
- give the push run its own aggregate name ([a9d2d21](https://github.com/skamansam/acpilot/commit/a9d2d218bfcb32e553d73b4b71656628dcc0164c))
- publish the required name from a pull request only ([713117f](https://github.com/skamansam/acpilot/commit/713117fed700387f33da36734ac033ba1c5f960b))
- run push checks on main only ([50c12f5](https://github.com/skamansam/acpilot/commit/50c12f558de77c2a25f6a4d169d143159343643d))

### Fixed

- let a merge keep a side that was already in the other ([5dbd8c7](https://github.com/skamansam/acpilot/commit/5dbd8c74533a004ff2bd98e266c823477f953d35))
- point the embedded helper at an absolute path ([f309885](https://github.com/skamansam/acpilot/commit/f309885330292aac9dc36574f846c5c8a578f7a2))
- build on the runner label this account has, and read the helper from the workspace root ([3750530](https://github.com/skamansam/acpilot/commit/37505307a47621c7ef5b6f8bc3db59c546f2dfac))

## 0.2.4 — 2026-10-25

### Changes

- Sessions get real terminals and a transcript that outlives the process (#295) ([59f211e](https://github.com/skamansam/acpilot/commit/59f211ed7bf2842749d6f0ce23d2c87a9687af84))

## 0.2.3 — 2026-10-25

### Changes

- An agent's terminal is a real process, and its output is a bounded ring ([782b973](https://github.com/skamansam/acpilot/commit/782b9738f7d40494c5ab380ac299e5b229050d31))

## 0.2.2 — 2026-10-25

### Changes

- The roadmap tools live in the repo, and every issue has its parent ([40cec08](https://github.com/skamansam/acpilot/commit/40cec08211509da5ed986d45dcfa3292eaf882a6))

## 0.2.1 — 2026-10-25

### Changes

- tokio 1.54.1 in the handshake probe ([5609fe7](https://github.com/skamansam/acpilot/commit/5609fe75f5477cda0cda594b34e4b37f11c86ddf))

## 0.2.0 — 2026-10-25

### Changes

- The web UI is built from web/, the app ships, and CI says which platform cares ([5ec20ee](https://github.com/skamansam/acpilot/commit/5ec20eead1d7f9071f35b3a9e1d418e8b01e73f0))

## 0.1.0 — 2026-10-24

### Changes

- Scaffold the P1 workspace so every later phase has a floor ([be0067a](https://github.com/skamansam/acpilot/commit/be0067a233d14d16b31e88275afbccf126fe93c0))
- Make CI pass on Windows and under cargo-deny ([b35c7ef](https://github.com/skamansam/acpilot/commit/b35c7efc54530870e77fb7b889f90ed8c610f977))
- Add the field manual: a docs site with an honest instrument panel ([18e5a6d](https://github.com/skamansam/acpilot/commit/18e5a6d407f512c3974dcb968312f666070b27c8))
- Gate the docs deploy on a Pages-enabled repository ([7bf96fd](https://github.com/skamansam/acpilot/commit/7bf96fdac4e4a21c44c7ff336d3eb5ae9aac8ae6))
- Point the docs at the manual, not at a URL that does not exist yet ([cc5dd76](https://github.com/skamansam/acpilot/commit/cc5dd765812bc5412398d44fc5b59240fcb0a386))
- Point the site at the domain it is actually served from ([8af00e1](https://github.com/skamansam/acpilot/commit/8af00e1d60083f4334e78f75a1b431421d6aabfb))
- Add the model lab: local models as agents, and a bridge for remote drivers ([074dfb5](https://github.com/skamansam/acpilot/commit/074dfb51ae39025841b2d8e84af61ea1d38fe82f))
- Add acpilot-model: discovery, chat, and probes for local providers ([8dfffba](https://github.com/skamansam/acpilot/commit/8dfffba9b064eeff51923f84a89643c48db05010))
- Report probed capabilities without unsetting what the server said ([ae01fe1](https://github.com/skamansam/acpilot/commit/ae01fe17acb1e0eabad7e6999d6cadbbe0c2e5aa))
- Draw the diagrams instead of typing them ([d6a97ea](https://github.com/skamansam/acpilot/commit/d6a97ea00526e2348e2e3062e62959acf1d13c44))
- Make the selected menu item readable, and let Docs install again ([fd72fd4](https://github.com/skamansam/acpilot/commit/fd72fd46b15ad936eb5f29a5167256e925be4b66))
- Add the mod shop: declarative extensions, approved per profile ([56af503](https://github.com/skamansam/acpilot/commit/56af503b17dbbf2b5209c86cdb704f31e1cd038e))
- Refresh the docs lock so npm ci works again ([3fe8bda](https://github.com/skamansam/acpilot/commit/3fe8bda93569a337d63511b380a5fd983f88ea58))
- Load extensions from data, and let the built-ins prove the schema ([49c00dc](https://github.com/skamansam/acpilot/commit/49c00dcfc37705c840e0d2655e3c4bc7238f23f1))
- Install extensions into a checksummed store, and approve them per profile ([2f114a3](https://github.com/skamansam/acpilot/commit/2f114a334c37657a2659e4cd81ab149bbd33f2b8))
- Negotiate LSP position encodings, and prove the client against three servers ([36bcad4](https://github.com/skamansam/acpilot/commit/36bcad438f304e554d7d3f99951bb534efffd333))
- Correct the P0-7 notes to the measured progress and dependency counts ([1703232](https://github.com/skamansam/acpilot/commit/1703232664f324916b9a0f26483f0b3f6b254fb5))
- Pin the wire contract with tests, and define integration stats ([c3f3652](https://github.com/skamansam/acpilot/commit/c3f3652354703083ea2bb3af24ffbdb36bcf398d))
- Run nextest locally, the same command CI uses ([2fb7fd9](https://github.com/skamansam/acpilot/commit/2fb7fd9b2871c41167174ef0a1cddb8681c6fd17))
- Run the CI gate before every commit with prek ([bc37384](https://github.com/skamansam/acpilot/commit/bc373847d448dbcf5ab49fba636e489346a54798))
- Add git state, commit prompts, and skill discovery ([2e61259](https://github.com/skamansam/acpilot/commit/2e61259dedeb3c9233864bb628e31787d245209a))
- Drive two real ACP agents through one handshake client ([df3a82d](https://github.com/skamansam/acpilot/commit/df3a82d9ca2dfd61c5956205e10d14307a0d5c52))
- Drive two real TUIs through one PTY agent ([d082729](https://github.com/skamansam/acpilot/commit/d082729595bc6d0e64e2aa9d8e136fb8addb80f9))
- Name the platform the PTY spike actually ran on ([be3f71b](https://github.com/skamansam/acpilot/commit/be3f71ba47a59c0cf1b1637a46e2d4b819f17250))
- Name the platform the LSP note was measured on too ([6141657](https://github.com/skamansam/acpilot/commit/6141657e7b5f1ae9d211d03662f1133c21d9e52f))
- Drive the WSL helper from Windows and time the round trip ([203ecd2](https://github.com/skamansam/acpilot/commit/203ecd2325d703500fb97e09300f8821ae3ad576))
- Make one command own the spike checks ([2a1c1dc](https://github.com/skamansam/acpilot/commit/2a1c1dc69a626cc91355fd315e12c125ebc08f2d))
- Freeze the v1 endpoints, SSE taxonomy and error envelope ([e37ad2c](https://github.com/skamansam/acpilot/commit/e37ad2c43370607bfd1a3cc75a09c3de1ab94ee7))
- Describe the frozen routes on the schemas ([7ba8045](https://github.com/skamansam/acpilot/commit/7ba804538e3918847b2805a58c5e3bc912cdb44a))
- Give the host layer a platform seam, unix first ([b3c8a56](https://github.com/skamansam/acpilot/commit/b3c8a56506a459edcc69ad16e2a6a4ef4b94a690))
- Speak ACP through a real SSH channel and measure what survives ([254a2c4](https://github.com/skamansam/acpilot/commit/254a2c40f3dd0c85dee001a5ac224d2627c1cbdf))
- Check that the gpui pin builds, and record what it costs ([ea11218](https://github.com/skamansam/acpilot/commit/ea11218889e0f8fd85e7728ee1f19d36faa2b38d))
- Rename probes, land ConPTY and the SSH host, and measure gpui on the GPU ([6dd1a2e](https://github.com/skamansam/acpilot/commit/6dd1a2e4e5c196a9c0b21eb447cbda6af88f39fb))
- price the iced fallback and close P0-3 ([4a52492](https://github.com/skamansam/acpilot/commit/4a52492c5b289b5de2c982fad6e8116e512ea2ea))
- load agents.toml into validated specs and reload atomically ([5613106](https://github.com/skamansam/acpilot/commit/56131064d7db54be4e0a7079882fae62b74072a7))
- run sessions over a real child, and give agents.toml one reader ([1980425](https://github.com/skamansam/acpilot/commit/198042588a5d63e6da4ff175efd3c85ba03db1f3))
- serve fs/* through the host, and make an outside write wait ([faf168e](https://github.com/skamansam/acpilot/commit/faf168ef4288a9f45cba781d6b5f3f72c772a102))
- answer permission requests with a broker, and log who said so ([75ea3bb](https://github.com/skamansam/acpilot/commit/75ea3bb832e32b11e3f34537d9b4b77ecdc601d1))
- serve the pending permission list, and load [policy] from a profile ([28e771a](https://github.com/skamansam/acpilot/commit/28e771af9e73f002ebc9b2d61bd19ddf24b67c81))
- announce new permission requests over SSE, and load agents.toml ([fc381e8](https://github.com/skamansam/acpilot/commit/fc381e8965e2191295f80b6e93d8bfd0580cf7d1))
- three studio extensions, and what they demand of Tier 2 ([1022056](https://github.com/skamansam/acpilot/commit/1022056e4b020bbe9806747a7f6e8c19abfcc4f4))
- a database workbench, and one tool surface for all of them ([6f5c779](https://github.com/skamansam/acpilot/commit/6f5c7795dcae5492498f9bb2b8d3a67b8f679976))
- start the shell — shared theme tokens, real profiles, one window ([f7d9936](https://github.com/skamansam/acpilot/commit/f7d9936e78bd6d0598aba0e0019d048d3c76fd25))
- attribute first paint to its phases, and profile the window/device block ([f5936af](https://github.com/skamansam/acpilot/commit/f5936af41b33b4d053d0011f3ca8d3294ce41b80))
- lock the log crate the trace instrument needs ([d0d9ca3](https://github.com/skamansam/acpilot/commit/d0d9ca3a81c3a8750286c646d75575f9d69c35de))
- a menu bar, a command palette, and keys from one table ([54a243f](https://github.com/skamansam/acpilot/commit/54a243f5f58d1da4ef66b09efcfb472430d66fc0))
- give a second launch to the running process, not a new device ([964b260](https://github.com/skamansam/acpilot/commit/964b2607d84368a9d658356c49abaa4bef599040))
- Repair line-wrapped possessives left by the phase-rename sweep ([8424582](https://github.com/skamansam/acpilot/commit/842458216956f40c0d040d251c4d2b870b9142b7))
- The daemon owns sessions, and `acpilot tui` is the first client of them ([d27b535](https://github.com/skamansam/acpilot/commit/d27b535d0692303d39973c4c97e1cfd22723ce5d))
- Any client starts the daemon, and `acpilot tui` is one command ([7f69048](https://github.com/skamansam/acpilot/commit/7f69048889c13a1941cc66675b234da1b96bec68))
- draw the compass from its centre, and give it four points ([cea46f3](https://github.com/skamansam/acpilot/commit/cea46f3d91d447d29e9f9878331667929f165090))
- give the cardinal ticks a gradient that can be drawn ([2590f0d](https://github.com/skamansam/acpilot/commit/2590f0da150eb593ac3af27748385f8fe5421edd))
- a pane attaches to a screen, not to the start of a stream ([f268f75](https://github.com/skamansam/acpilot/commit/f268f75108add43fc30b2b0f6d78f58e659829ec))
- Files with an ETag, a socket to listen on, and a plan for forges ([f0dbbef](https://github.com/skamansam/acpilot/commit/f0dbbef0d8e0b83c1b879ac29f1b1fa2644fda79))
- the same eight-point compass as the logo ([58cf629](https://github.com/skamansam/acpilot/commit/58cf6292ad0ebe366078bc88b30f2ad153b247cd))
- `--addr` takes a bearer token, because a port has no mode bits ([c91e598](https://github.com/skamansam/acpilot/commit/c91e59852f3eb797c5e928392adbad140e50f5f8))
- The docs page is where a token gets pasted, so it is the one route that opens ([54fe512](https://github.com/skamansam/acpilot/commit/54fe512b02b475274af903ce28b1f35a9b7144df))
- The token is passed to a client, not looked up by one ([b1971a3](https://github.com/skamansam/acpilot/commit/b1971a341bda894f8e10dea09415b4b12cf03f80))
- The document says what the port asks for, so Swagger and a generated client know ([2a68df5](https://github.com/skamansam/acpilot/commit/2a68df5192b0084e5ceaef455c415140ade4bf90))
- A rotation is a rewrite, so nothing restarts ([ea8b40a](https://github.com/skamansam/acpilot/commit/ea8b40a6a374b2ea3ea84309aa05b5767596f321))
- A launch names a path, and the project and profile follow from it ([0500e05](https://github.com/skamansam/acpilot/commit/0500e05dff91485834acf5ad6313938b589a90f6))
- Say how this was built, on the first screen and at the bottom of every page ([030ee2f](https://github.com/skamansam/acpilot/commit/030ee2f2127ce1e9f9ac02833c648bf132d5b861))
- A merge is a release, and the labels say which one ([b6ef24b](https://github.com/skamansam/acpilot/commit/b6ef24b8fa551a43b76dfc8b0b3d63c78d439507))
- About is a menu item now, and it says what this is ([a1c6f94](https://github.com/skamansam/acpilot/commit/a1c6f946b6513b0e5f32e4532b230aa067f82554))
- A browser gets a page that says which build is answering, and can leave ([8375c2a](https://github.com/skamansam/acpilot/commit/8375c2a12bbc94ec1c2bac3781b8a36dec20aad1))

### Continuous integration

- build the desktop shell on every push, and guard the libc pin ([75fefa8](https://github.com/skamansam/acpilot/commit/75fefa8353283d6e2e4bf25ad5ff884b824683aa))

### Documentation

- publish the manifest schemas, and pin the table-of-contents column ([55f02e9](https://github.com/skamansam/acpilot/commit/55f02e915d6112bac7709a9f9a65f36be60a0df9))
- point the mod-shop manifest at the agent manifest it cites ([d332140](https://github.com/skamansam/acpilot/commit/d332140f35651f6bfe86b62386d0fd8ffa60a9f6))
- record the GUI framework decision as ADR 0009 ([8a87677](https://github.com/skamansam/acpilot/commit/8a8767761dce722e3b3530ccde36db445b6d391f))
- keep the planned-extension table in one piece ([4504694](https://github.com/skamansam/acpilot/commit/450469441bf694782a345cfddd3cdd2921b34ee2))
- call the phases by name, with the code kept in brackets ([fd4bda1](https://github.com/skamansam/acpilot/commit/fd4bda1e28ce53f21ea73ec4739d46f289fd9811))
- put the component packs and the blog extension on a planned shelf ([7362c15](https://github.com/skamansam/acpilot/commit/7362c1577f19a560257b04e502876ed5d49a9453))
- read the renamed phases back, and fix the sentences that broke ([91b020d](https://github.com/skamansam/acpilot/commit/91b020d148266fddb49f80d37fe65a8abe58d5f9))
