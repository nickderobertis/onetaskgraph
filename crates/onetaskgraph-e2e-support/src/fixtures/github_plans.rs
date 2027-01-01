//! The loopback board's answers to the reads of a whole project, and to the two forms of the
//! update that adds a comment and says what document it landed on.
//!
//! Each is answered from the same board state every other document is, so what a journey sees
//! differ between a plan read whole and its items read one by one is the plugin's doing.

use onetaskgraph_github_projects::graphql;
use serde_json::{Map, Value, json};

use super::{GITHUB_BOARD_EPOCH, GITHUB_COMMENTER, GitHubBoard};

// llmlint: ignore[code_lands_in_the_domain_that_owns_it] AGENTS.md puts every loopback server in this shared harness, once, and these are that board's own answers, read from the private state every other answer of `GitHubBoard` is read from, so no suite can give them from outside it; the reason recorded on `GitHubBoard` in fixtures.rs is theirs.
/// The answer to `query`, when it is one of these.
pub(super) fn answer(board: &mut GitHubBoard, query: &str, variables: &Value) -> Option<Value> {
    let id = &variables["id"];
    Some(match graphql::inventoried(query) {
        graphql::PLAN_WHOLE => {
            json!({"viewer": viewer(), "node": board.plan_members(id, variables, GitHubBoard::plan_item)})
        }
        graphql::PLAN_OF_DOCUMENT => {
            let project = board.plan_find(id).map(|item| item["parent"].clone());
            let node = project.map(|project| {
                json!({"__typename": "Issue", "id": id,
                       "project": board.plan_members(&project, variables, GitHubBoard::plan_item)})
            });
            json!({"viewer": viewer(), "node": node})
        }
        graphql::PLAN_LIGHT => {
            let mut answered = board.plan_slots(variables);
            answered.insert("viewer".into(), viewer());
            answered.insert("board".into(), board.plan_options(variables));
            answered.insert(
                "node".into(),
                board.plan_members(id, variables, GitHubBoard::plan_mark),
            );
            Value::Object(answered)
        }
        graphql::PLAN_MOVED => {
            let mut answered = board.plan_slots(variables);
            answered.insert("viewer".into(), viewer());
            Value::Object(answered)
        }
        graphql::ADD_COMMENT_SEEN | graphql::ADD_COMMENT_READ => {
            let input = &variables["input"];
            let subject = input["subjectId"].as_str().expect("a subject").to_owned();
            assert!(
                board.plan_find(&input["subjectId"]).is_some(),
                "addComment names {subject}, which is no issue on this board"
            );
            let added = board.comment(&subject, input["body"].as_str().expect("a comment's body"));
            let item = board
                .plan_find(&input["subjectId"])
                .expect("the subject")
                .clone();
            let subject = if query == graphql::ADD_COMMENT_SEEN {
                json!({"id": item["id"], "title": item["title"],
                       "createdAt": created(&item), "lastEditedAt": item["lastEditedAt"]})
            } else {
                let mut whole = board.plan_item(&item);
                whole.as_object_mut().expect("an issue").remove("comments");
                whole
            };
            json!({"addComment": {"subject": subject,
                                  "commentEdge": {"node": GitHubBoard::comment_node(&added)}}})
        }
        _ => return None,
    })
}

fn viewer() -> Value {
    json!({"login": GITHUB_COMMENTER})
}

/// The first of `times` a journey gave: GitHub always says when an issue was created and last
/// changed, so one seeded without a time answers this board's epoch.
fn said<'a>(times: impl IntoIterator<Item = &'a Value>) -> Value {
    times
        .into_iter()
        .find(|at| at.is_string())
        .cloned()
        .unwrap_or_else(|| json!(GITHUB_BOARD_EPOCH))
}

fn created(item: &Value) -> Value {
    said([&item["createdAt"], &item["born"]])
}

impl GitHubBoard {
    fn plan_find(&self, id: &Value) -> Option<&Value> {
        self.items
            .iter()
            .find(|item| item["id"] == *id && !Self::is_draft(item))
    }

    /// The issue `id` with a page of its sub-issues, each as `select` answers one, or `null`.
    fn plan_members(
        &self,
        id: &Value,
        variables: &Value,
        select: impl Fn(&Self, &Value) -> Value,
    ) -> Value {
        let Some(item) = self.plan_find(id) else {
            return Value::Null;
        };
        let offset = variables["after"].as_str().map_or(0, |cursor| {
            cursor.parse::<usize>().expect("a numeric cursor")
        });
        let first = usize::try_from(variables["planFirst"].as_u64().expect("planFirst"))
            .expect("planFirst fits usize");
        let children: Vec<&Value> = self
            .items
            .iter()
            .filter(|child| child["parent"] == *id)
            .collect();
        let end = (offset + first).min(children.len());
        let mut node = select(self, item);
        node["__typename"] = json!("Issue");
        node["subIssues"] = json!({
            "nodes": children[offset.min(end)..end]
                .iter().map(|child| select(self, child)).collect::<Vec<_>>(),
            "pageInfo": {"hasNextPage": end < children.len(), "endCursor": end.to_string()}});
        node
    }

    /// One issue as `PlanItem` and `PlanComments` select it.
    fn plan_item(&self, item: &Value) -> Value {
        let mut issue = self.as_issue(item);
        for uncounted in ["commentCount", "relationshipEvents"] {
            issue.as_object_mut().expect("an issue").remove(uncounted);
        }
        issue["createdAt"] = created(item);
        issue["updatedAt"] = said([&item["updatedAt"]]);
        issue["lastEditedAt"] = item["lastEditedAt"].clone();
        for card in issue["projectItems"]["nodes"]
            .as_array_mut()
            .expect("an issue's cards")
        {
            *card = self.plan_card(card);
        }
        issue["blockedBy"] = self.plan_blockers(&item["id"]);
        issue["comments"] = self.comment_connection(&item["id"], &Value::Null, &json!(100));
        issue
    }

    /// `card`, its values each under the name of the field a whole read asks for it by.
    fn plan_card(&self, card: &Value) -> Value {
        let named = |field: &str| {
            card["fieldValues"]["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|value| value["field"]["name"] == field)
                .cloned()
                .map_or(Value::Null, |mut value| {
                    if value.get("name").is_some() {
                        value["optionId"] = self.plan_option(field, &value["name"]);
                    }
                    value["field"] = json!({"id": value["field"]["id"],
                                            "name": value["field"]["name"]});
                    value
                })
        };
        json!({"id": card["id"], "updatedAt": said([&card["updatedAt"]]), "project": card["project"],
               "status": named("Status"), "priority": named("Priority"),
               "origin": named("onetaskgraph.origin")})
    }

    fn plan_option(&self, field: &str, name: &Value) -> Value {
        self.plan_options_of(field)
            .as_array()
            .into_iter()
            .flatten()
            .find(|option| option["name"] == *name)
            .map_or(Value::Null, |option| option["id"].clone())
    }

    fn plan_options_of(&self, field: &str) -> Value {
        match field {
            "Status" => self.options(),
            _ => self.priority_field_options().unwrap_or(Value::Null),
        }
    }

    /// Each of the board's two single-select fields the read asks for, as `PlanOptions` selects
    /// one. GitHub refuses the whole request for a field the board does not have — "Could not
    /// resolve to a Unions::ProjectV2FieldConfiguration with the name Priority", observed on a
    /// real board on 2027-01-01 — so no journey may ask for one.
    fn plan_options(&self, variables: &Value) -> Value {
        assert_eq!(
            variables["board"],
            json!("PVT-board"),
            "the board a plan read names"
        );
        let mut fields = Map::new();
        for (alias, held, name) in [
            ("status", "statusHeld", "Status"),
            ("priority", "priorityHeld", "Priority"),
        ] {
            if variables[held] != json!(true) {
                continue;
            }
            let options = self.plan_options_of(name);
            let options = options.as_array().unwrap_or_else(|| {
                panic!("GitHub refuses a read of the field {name}, which this board lacks")
            });
            let named: Vec<Value> = options
                .iter()
                .map(|option| json!({"id": option["id"], "name": option["name"]}))
                .collect();
            fields.insert(alias.to_owned(), json!({"options": named}));
        }
        Value::Object(fields)
    }

    /// One issue as `PlanMark` selects it: its times, and what no time shows.
    fn plan_mark(&self, item: &Value) -> Value {
        let cards: Vec<Value> = self
            .memberships(item)
            .iter()
            .take(3)
            .map(|card| json!({"id": card["id"], "u": said([&card["updatedAt"]])}))
            .collect();
        let blockers = self.plan_blockers(&item["id"]);
        json!({"id": item["id"], "title": item["title"], "e": item["lastEditedAt"],
               "u": said([&item["updatedAt"]]), "s": item["state"], "r": item["reason"],
               "p": {"n": cards}, "b": {"n": blockers["nodes"], "i": blockers["pageInfo"]}})
    }

    fn plan_blockers(&self, id: &Value) -> Value {
        let all = self.related(id.as_str().expect("an id"), false);
        let all = all.as_array().expect("related issues");
        json!({"nodes": all.iter().take(50).map(|far| json!({"id": far["id"]})).collect::<Vec<_>>(),
               "pageInfo": {"hasNextPage": all.len() > 50}})
    }

    /// Every slot `variables` binds, each answered as its fragment selects it.
    fn plan_slots(&self, variables: &Value) -> Map<String, Value> {
        let mut answered = Map::new();
        for (slot, id) in variables.as_object().into_iter().flatten() {
            let kind = slot.trim_end_matches(|c: char| c.is_ascii_digit());
            if kind == slot || !onetaskgraph_github_projects::PLAN_SLOTS.contains(&kind) {
                continue;
            }
            let node = if kind == "label" {
                self.items
                    .iter()
                    .flat_map(|item| item["labels"].as_array().into_iter().flatten())
                    .find(|pair| pair[0] == *id)
                    .map(|pair| {
                        json!({"id": pair[0], "name": pair[1],
                               "color": pair.get(2).cloned().unwrap_or(Value::Null)})
                    })
            } else {
                self.plan_find(id).map(|item| match kind {
                    "document" => self.plan_document(item),
                    "item" => self.plan_item(item),
                    _ => self.plan_far(item, kind == "unknown"),
                })
            };
            answered.insert(slot.clone(), node.unwrap_or(Value::Null));
        }
        answered
    }

    fn plan_document(&self, item: &Value) -> Value {
        let whole = self.plan_item(item);
        let cards: Vec<Value> = whole["projectItems"]["nodes"]
            .as_array()
            .expect("an issue's cards")
            .iter()
            .map(|card| {
                json!({"project": {"number": card["project"]["number"]},
                       "origin": card["origin"]})
            })
            .collect();
        json!({"id": item["id"], "updatedAt": said([&item["updatedAt"]]), "labels": whole["labels"],
               "projectItems": {"nodes": cards}, "comments": whole["comments"]})
    }

    fn plan_far(&self, item: &Value, body: bool) -> Value {
        let whole = self.as_issue(item);
        let mut far = json!({"id": item["id"], "createdAt": created(item),
                             "updatedAt": said([&item["updatedAt"]]), "lastEditedAt": item["lastEditedAt"],
                             "parent": whole["parent"],
                             "subIssuesSummary": whole["subIssuesSummary"]});
        if body {
            far["title"] = item["title"].clone();
            far["body"] = item["body"].clone();
        }
        far
    }
}
