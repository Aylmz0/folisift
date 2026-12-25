# Triage Labels

The skills speak in terms of five canonical triage roles. This file maps those
roles to the actual label strings used in this repo's issue tracker.

| Label in mattpocock/skills | Label in our tracker | Meaning |
|---|---|---|
| `needs-triage` | `needs-triage` | Maintainer needs to evaluate this issue |
| `needs-info` | `needs-info` | Waiting on reporter for more information |
| `ready-for-agent` | `ready-for-agent` | Fully specified, ready for an AFK agent |
| `ready-for-human` | `ready-for-human` | Requires human implementation |
| `wontfix` | `wontfix` | Will not be actioned |

## Type labels

Category roles `bug` and `enhancement` are used as-is.

## Fleet compatibility

Fleet coordination labels are additive where used and coexist with the triage
states and type labels above:

| Label | Meaning |
|---|---|
| `lane:*` | Workstream/lane selected by the Lead for dispatch and serialization |
| `in-review` | Work is in review / awaiting Reviewer verdict |
| `blocked` | Work cannot proceed until a dependency or decision clears |
| `merge-conflict` | PR conflicts with base; occupies the repo merge queue until fixed |

When a skill mentions a role, use the corresponding label string from this
table. If the tracker already has different names, edit the right-hand column
rather than creating duplicate labels. Existing repository wording may be
localized, but these label names and meanings stay compatible with the fleet
dispatcher, Lead, Reviewer and Maintainer flows.
