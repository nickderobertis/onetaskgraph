# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.23.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.23.0...onetaskgraph-linear-v0.23.1) - 2027-01-01

### Performance

- *(sources)* list documents and projects without reading the whole board, and batch cached Linear searches ([#4274](https://github.com/nickderobertis/onetaskgraph/pull/4274))

## [0.23.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.22.0...onetaskgraph-linear-v0.23.0) - 2027-01-01

### Added

- *(documents)* [**breaking**] title a document in a tracker from its own title template ([#4273](https://github.com/nickderobertis/onetaskgraph/pull/4273))
- *(copy)* [**breaking**] refuse a copy that would void a review by dropping a link's title ([#4264](https://github.com/nickderobertis/onetaskgraph/pull/4264))

## [0.21.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.20.4...onetaskgraph-linear-v0.21.0) - 2026-12-21

### Added

- *(linear)* [**breaking**] keep a plan as one issue with its tasks and documents as sub-issues, and attach files ([#4251](https://github.com/nickderobertis/onetaskgraph/pull/4251))

## [0.20.4](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.20.3...onetaskgraph-linear-v0.20.4) - 2026-12-19

### Fixed

- *(linear)* keep document approvals where Linear accepts a new comment ([#4244](https://github.com/nickderobertis/onetaskgraph/pull/4244))

## [0.20.2](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.20.1...onetaskgraph-linear-v0.20.2) - 2026-12-15

### Fixed

- *(linear)* anchor document approval comments with quoted text ([#4225](https://github.com/nickderobertis/onetaskgraph/pull/4225))

## [0.18.6](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.18.5...onetaskgraph-linear-v0.18.6) - 2026-12-09

### Added

- record a hosted document's approval as one comment on it ([#4179](https://github.com/nickderobertis/onetaskgraph/pull/4179))

## [0.18.4](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.18.3...onetaskgraph-linear-v0.18.4) - 2026-12-09

### Added

- *(linear)* a project-scoped Linear source reuses its project or creates new ones, as new_projects says ([#4160](https://github.com/nickderobertis/onetaskgraph/pull/4160))

## [0.18.2](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.18.1...onetaskgraph-linear-v0.18.2) - 2026-12-08

### Fixed

- *(copy)* preserve valid attestations across equivalent tracker formatting ([#4159](https://github.com/nickderobertis/onetaskgraph/pull/4159))

## [0.18.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.18.0...onetaskgraph-linear-v0.18.1) - 2026-12-06

### Added

- *(copy)* ask each private source only about the addresses a public copy names ([#4151](https://github.com/nickderobertis/onetaskgraph/pull/4151))

## [0.18.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.17.6...onetaskgraph-linear-v0.18.0) - 2026-12-04

### Added

- *(comments)* [**breaking**] narrow listings by a projected board field and answer each commented task with its field values ([#4133](https://github.com/nickderobertis/onetaskgraph/pull/4133))

## [0.16.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.15.1...onetaskgraph-linear-v0.16.0) - 2026-11-25

### Added

- *(status)* [**breaking**] add an in-review status category every source maps, reads and writes ([#4091](https://github.com/nickderobertis/onetaskgraph/pull/4091))

### Fixed

- *(linear)* convert every authored details block a write sends to Linear ([#4092](https://github.com/nickderobertis/onetaskgraph/pull/4092))

## [0.15.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.15.0...onetaskgraph-linear-v0.15.1) - 2026-11-22

### Added

- tell the request gate when every admitted request ends, answered, failed or dropped ([#4080](https://github.com/nickderobertis/onetaskgraph/pull/4080))

## [0.15.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.14.21...onetaskgraph-linear-v0.15.0) - 2026-11-22

### Added

- [**breaking**] close the issue a status write leaves open, list only open board items, close duplicates, read quota ([#4077](https://github.com/nickderobertis/onetaskgraph/pull/4077))

## [0.14.20](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.14.19...onetaskgraph-linear-v0.14.20) - 2026-11-21

### Fixed

- *(linear)* return every issue a batched read asks for by its key ([#4070](https://github.com/nickderobertis/onetaskgraph/pull/4070))

## [0.14.19](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.14.18...onetaskgraph-linear-v0.14.19) - 2026-11-20

### Added

- *(linear)* keep item metadata in a collapsed block, and migrate legacy slots ([#4065](https://github.com/nickderobertis/onetaskgraph/pull/4065))

## [0.14.15](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.14.14...onetaskgraph-linear-v0.14.15) - 2026-11-13

### Added

- project lists and maps onto board fields, and metadata fields onto a collapsed Linear section ([#4028](https://github.com/nickderobertis/onetaskgraph/pull/4028))

## [0.14.14](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.14.13...onetaskgraph-linear-v0.14.14) - 2026-11-12

### Added

- assign items to people on every plugin, opt-in per source ([#3984](https://github.com/nickderobertis/onetaskgraph/pull/3984))

## [0.14.13](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.14.12...onetaskgraph-linear-v0.14.13) - 2026-11-11

### Added

- add a parent relation and typed links between items ([#3982](https://github.com/nickderobertis/onetaskgraph/pull/3982))

### Fixed

- *(ci)* keep lint within its timeout and make the Windows and Linear-live flakes deterministic ([#3981](https://github.com/nickderobertis/onetaskgraph/pull/3981))

## [0.14.12](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.14.11...onetaskgraph-linear-v0.14.12) - 2026-11-11

### Added

- batch searches, copies, comments and held updates, and send fewer Linear and GitHub requests ([#3977](https://github.com/nickderobertis/onetaskgraph/pull/3977))
- *(copy)* write expandable blocks in each destination's collapsible form ([#3976](https://github.com/nickderobertis/onetaskgraph/pull/3976))
- report oversize copies before writing and screen a public copy in one batch ([#3971](https://github.com/nickderobertis/onetaskgraph/pull/3971))

## [0.14.10](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.14.9...onetaskgraph-linear-v0.14.10) - 2026-11-10

### Added

- hold writes to an item's version and list comments since a watermark ([#3969](https://github.com/nickderobertis/onetaskgraph/pull/3969))

## [0.14.8](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.14.7...onetaskgraph-linear-v0.14.8) - 2026-11-08

### Fixed

- find a copy's earlier Linear counterparts without duplicating them ([#3931](https://github.com/nickderobertis/onetaskgraph/pull/3931))

## [0.13.3](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.13.2...onetaskgraph-linear-v0.13.3) - 2026-11-03

### Added

- *(copy)* land section links on each destination's own heading anchors ([#3868](https://github.com/nickderobertis/onetaskgraph/pull/3868))

## [0.13.2](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.13.1...onetaskgraph-linear-v0.13.2) - 2026-11-03

### Fixed

- *(linear)* create new Linear projects again and read an absent id as absent ([#3867](https://github.com/nickderobertis/onetaskgraph/pull/3867))

## [0.13.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.13.0...onetaskgraph-linear-v0.13.1) - 2026-11-01

### Fixed

- set up GitHub project fields with the inputs GitHub accepts ([#3842](https://github.com/nickderobertis/onetaskgraph/pull/3842))
- *(linear)* retire standing live-test identities no current lane owns ([#3848](https://github.com/nickderobertis/onetaskgraph/pull/3848))

## [0.12.14](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.12.13...onetaskgraph-linear-v0.12.14) - 2026-10-31

### Added

- *(copy)* make a create safe to retry and guard a copy's status and priority writes ([#3838](https://github.com/nickderobertis/onetaskgraph/pull/3838))

## [0.12.13](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.12.12...onetaskgraph-linear-v0.12.13) - 2026-10-30

### Added

- project human tasks through existing tracker routing ([#3824](https://github.com/nickderobertis/onetaskgraph/pull/3824))

## [0.12.10](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.12.9...onetaskgraph-linear-v0.12.10) - 2026-10-29

### Fixed

- *(live)* keep the Linear test team under its document limit ([#3811](https://github.com/nickderobertis/onetaskgraph/pull/3811))

## [0.12.4](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.12.3...onetaskgraph-linear-v0.12.4) - 2026-10-25

### Fixed

- *(linear)* [**breaking**] take what Linear stores from each write's own answer ([#3762](https://github.com/nickderobertis/onetaskgraph/pull/3762))

## [0.12.2](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.12.1...onetaskgraph-linear-v0.12.2) - 2026-10-25

### Performance

- *(cli)* cut store start-up and plan loading ([#3746](https://github.com/nickderobertis/onetaskgraph/pull/3746))

## [0.12.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.11.1...onetaskgraph-linear-v0.12.0) - 2026-10-24

### Added

- [**breaking**] read dependencies from a task's own record, naming private ones opaquely ([#3724](https://github.com/nickderobertis/onetaskgraph/pull/3724))

### Performance

- cut backend requests per dependency read, status write and settlement ([#3727](https://github.com/nickderobertis/onetaskgraph/pull/3727))

## [0.9.2](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.9.1...onetaskgraph-linear-v0.9.2) - 2026-10-20

### Added

- *(copy)* [**breaking**] record the body_digest of what Linear stores ([#3687](https://github.com/nickderobertis/onetaskgraph/pull/3687))

## [0.9.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.9.0...onetaskgraph-linear-v0.9.1) - 2026-10-20

### Performance

- *(copy)* copy and list a plan without reading the whole board ([#3679](https://github.com/nickderobertis/onetaskgraph/pull/3679))

## [0.9.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.8.0...onetaskgraph-linear-v0.9.0) - 2026-10-19

### Added

- *(status)* [**breaking**] move a project item with its issue's closure and set a project's status ([#3681](https://github.com/nickderobertis/onetaskgraph/pull/3681))

## [0.8.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.7.3...onetaskgraph-linear-v0.8.0) - 2026-10-19

### Added

- *(status)* [**breaking**] complete landed issues and skip unrepresentable copies ([#3677](https://github.com/nickderobertis/onetaskgraph/pull/3677))

## [0.7.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.7.0...onetaskgraph-linear-v0.7.1) - 2026-10-15

### Added

- *(cache)* serve Linear comments and dependency reads from the cache ([#3619](https://github.com/nickderobertis/onetaskgraph/pull/3619))

## [0.7.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.6.1...onetaskgraph-linear-v0.7.0) - 2026-10-14

### Added

- *(cache)* [**breaking**] cache every vouched project and document read ([#3609](https://github.com/nickderobertis/onetaskgraph/pull/3609))

## [0.6.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.5.0...onetaskgraph-linear-v0.6.0) - 2026-10-12

### Added

- *(cache)* [**breaking**] cache remote items and comments per source, served only against a token in hand ([#3595](https://github.com/nickderobertis/onetaskgraph/pull/3595))

## [0.5.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.4.0...onetaskgraph-linear-v0.5.0) - 2026-10-12

### Added

- *(copy)* [**breaking**] carry comments, skip items unchanged since the last copy, and copy by query ([#3593](https://github.com/nickderobertis/onetaskgraph/pull/3593))

## [0.4.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.3.12...onetaskgraph-linear-v0.4.0) - 2026-10-10

### Added

- *(github-projects)* [**breaking**] project configured metadata onto board text fields ([#3583](https://github.com/nickderobertis/onetaskgraph/pull/3583))

## [0.3.12](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.3.11...onetaskgraph-linear-v0.3.12) - 2026-10-10

### Added

- classify store items and enforce private destinations ([#3580](https://github.com/nickderobertis/onetaskgraph/pull/3580))

## [0.3.8](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.3.7...onetaskgraph-linear-v0.3.8) - 2026-10-08

### Added

- *(linear)* upload image assets through Linear's file upload ([#3561](https://github.com/nickderobertis/onetaskgraph/pull/3561))

## [0.3.7](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.3.6...onetaskgraph-linear-v0.3.7) - 2026-10-08

### Fixed

- name no real organization's configuration in onetaskgraph's examples, fixtures and tests ([#3551](https://github.com/nickderobertis/onetaskgraph/pull/3551))

## [0.3.3](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.3.2...onetaskgraph-linear-v0.3.3) - 2026-10-07

### Added

- *(assets)* carry image assets with tasks and documents across copies ([#3392](https://github.com/nickderobertis/onetaskgraph/pull/3392))

## [0.3.2](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.3.1...onetaskgraph-linear-v0.3.2) - 2026-10-06

### Added

- *(projects)* render a project's description from a template, with provenance and stored answers ([#3334](https://github.com/nickderobertis/onetaskgraph/pull/3334))

## [0.3.1](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.3.0...onetaskgraph-linear-v0.3.1) - 2026-10-06

### Added

- *(engine)* let a long-lived Engine end a command so sources drop what a person can change ([#3307](https://github.com/nickderobertis/onetaskgraph/pull/3307))

## [0.3.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.58...onetaskgraph-linear-v0.3.0) - 2026-10-06

### Added

- *(status)* [**breaking**] scope status_mapping by item kind, refuse unmapped statuses, and drop Linear's by-type fallback ([#3262](https://github.com/nickderobertis/onetaskgraph/pull/3262))

## [0.2.56](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.55...onetaskgraph-linear-v0.2.56) - 2026-10-02

### Added

- *(linear)* bring the Linear source to parity with GitHub Projects ([#3160](https://github.com/nickderobertis/onetaskgraph/pull/3160))

## [0.2.52](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.51...onetaskgraph-linear-v0.2.52) - 2026-09-29

### Added

- *(github-projects)* answer text, metadata and origin queries with GitHub's own search ([#2983](https://github.com/nickderobertis/onetaskgraph/pull/2983))

## [0.2.50](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.49...onetaskgraph-linear-v0.2.50) - 2026-09-29

### Added

- *(query)* filter tasks by comment activity with --commented-since ([#2916](https://github.com/nickderobertis/onetaskgraph/pull/2916))

## [0.2.48](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.47...onetaskgraph-linear-v0.2.48) - 2026-09-28

### Added

- *(task)* add a targeted task update and classify budget exhaustion ([#2805](https://github.com/nickderobertis/onetaskgraph/pull/2805))

## [0.2.45](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.44...onetaskgraph-linear-v0.2.45) - 2026-09-26

### Added

- *(task)* add a first-class task priority and a field-setup verb ([#2613](https://github.com/nickderobertis/onetaskgraph/pull/2613))

## [0.2.44](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.43...onetaskgraph-linear-v0.2.44) - 2026-09-26

### Added

- *(task)* report the backend's short handle as a task's key ([#2585](https://github.com/nickderobertis/onetaskgraph/pull/2585))

## [0.2.35](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.34...onetaskgraph-linear-v0.2.35) - 2026-09-17

### Fixed

- *(linear)* page the live journey's document reads to exhaustion ([#1508](https://github.com/nickderobertis/onetaskgraph/pull/1508))

## [0.2.34](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.33...onetaskgraph-linear-v0.2.34) - 2026-09-16

### Added

- *(metadata)* add task, document and project metadata set verbs ([#1314](https://github.com/nickderobertis/onetaskgraph/pull/1314))

### Fixed

- *(linear)* tell a missing label apart from a duplicated one ([#1436](https://github.com/nickderobertis/onetaskgraph/pull/1436))
- *(linear)* wait for deleted documents to become unreadable ([#1383](https://github.com/nickderobertis/onetaskgraph/pull/1383))

## [0.2.32](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.31...onetaskgraph-linear-v0.2.32) - 2026-09-15

### Added

- *(status)* add a queued category, a status-only write, and a delivers relation ([#1145](https://github.com/nickderobertis/onetaskgraph/pull/1145))

## [0.2.31](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.30...onetaskgraph-linear-v0.2.31) - 2026-09-14

### Added

- *(cli)* comment on a task with task comment add, list, edit and delete across every plugin ([#1073](https://github.com/nickderobertis/onetaskgraph/pull/1073))

## [0.2.24](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.23...onetaskgraph-linear-v0.2.24) - 2026-09-06

### Fixed

- *(live)* stop the startup sweep touching a run in flight, and land it past this repository's own merge path ([#538](https://github.com/nickderobertis/onetaskgraph/pull/538))

## [0.2.22](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.21...onetaskgraph-linear-v0.2.22) - 2026-09-04

### Added

- *(github-projects)* account for what the live tests spend, reduce it, and refuse a run the account cannot afford ([#280](https://github.com/nickderobertis/onetaskgraph/pull/280))

## [0.2.18](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.17...onetaskgraph-linear-v0.2.18) - 2026-09-01

### Added

- *(linear)* hold documents as native Linear documents and report their locations ([#201](https://github.com/nickderobertis/onetaskgraph/pull/201))

### Fixed

- *(github-projects)* read GitHub's secondary rate limiter as one, and stop the copy outrunning it ([#173](https://github.com/nickderobertis/onetaskgraph/pull/173))

## [0.2.14](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.13...onetaskgraph-linear-v0.2.14) - 2026-09-01

### Added

- *(plugin-api)* give the source contract documents and locations ([#114](https://github.com/nickderobertis/onetaskgraph/pull/114))

## [0.2.13](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.12...onetaskgraph-linear-v0.2.13) - 2026-08-30

### Fixed

- make project copy atomic, publish the npm package, and provision the pre-push gate ([#87](https://github.com/nickderobertis/onetaskgraph/pull/87))

## [0.2.12](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.11...onetaskgraph-linear-v0.2.12) - 2026-08-29

### Fixed

- *(github-projects)* apply every predicate a query carries and declare it ([#65](https://github.com/nickderobertis/onetaskgraph/pull/65))

## [0.2.9](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.2.8...onetaskgraph-linear-v0.2.9) - 2026-08-28

### Added

- add draft to the status vocabulary and default local-md to backlog ([#54](https://github.com/nickderobertis/onetaskgraph/pull/54))

## [0.2.0](https://github.com/nickderobertis/onetaskgraph/compare/onetaskgraph-linear-v0.1.0...onetaskgraph-linear-v0.2.0) - 2026-08-26

### Added

- *(linear)* write tasks, projects, metadata and native dependency relations ([#31](https://github.com/nickderobertis/onetaskgraph/pull/31))
- *(api)* [**breaking**] carry custom metadata, repositories, and edges that leave the project ([#25](https://github.com/nickderobertis/onetaskgraph/pull/25))

## [0.1.0](https://github.com/nickderobertis/onetaskgraph/releases/tag/onetaskgraph-linear-v0.1.0) - 2026-08-25

### Added

- *(release)* automate versioning, publication and the proven end-user install path ([#15](https://github.com/nickderobertis/onetaskgraph/pull/15))
- *(linear)* draft the Linear source against its real GraphQL shapes, without live credentials ([#10](https://github.com/nickderobertis/onetaskgraph/pull/10))
- establish the onetaskgraph workspace, its gate, its CI and its plugin contract ([#1](https://github.com/nickderobertis/onetaskgraph/pull/1))
