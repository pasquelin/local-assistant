//! A fictional library in memory: books, members, loans and reservations.
use local_assistant_core::{Application, values::Values};
use serde_json::{Map, Value, json};

const APPLICATION: &str = include_str!("../../../examples/library/application.json");
const DATA: &str = include_str!("../../../examples/library/data.json");
const LOAN_DAYS: i64 = 21;

/// What the library declares to the assistant.
pub fn application() -> Result<Application, serde_json::Error> {
    serde_json::from_str(APPLICATION)
}

pub struct Library {
    data: Map<String, Value>,
    next: usize,
}

fn text<'a>(record: &'a Value, name: &str) -> &'a str {
    record.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn number(record: &Value, name: &str) -> i64 {
    record.get(name).and_then(Value::as_i64).unwrap_or_default()
}

/// The words of the query, in any order, without capital letters.
fn matches(record: &Value, names: &[&str], query: &str) -> bool {
    let read = names
        .iter()
        .map(|name| text(record, name).to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| read.contains(word.trim_matches('.')))
}

impl Library {
    pub fn new() -> Result<Self, serde_json::Error> {
        Ok(Self {
            data: serde_json::from_str(DATA)?,
            next: 100,
        })
    }

    #[must_use]
    pub fn records(&self, list: &str) -> &[Value] {
        self.data
            .get(list)
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }

    /// Changes the records of a list. A missing list is empty.
    fn edit(&mut self, list: &str, edit: impl FnOnce(&mut Vec<Value>)) {
        let own = self.data.entry(list).or_insert_with(|| json!([]));
        if let Value::Array(records) = own {
            edit(records);
        }
    }

    fn find(&self, list: &str, id: &str) -> Result<&Value, String> {
        self.records(list)
            .iter()
            .find(|record| text(record, "id") == id)
            .ok_or_else(|| format!("nothing in {list} has the identifier {id}"))
    }

    fn change(&mut self, list: &str, id: &str, name: &str, value: Value) -> Result<String, String> {
        self.find(list, id)?;
        self.edit(list, |records| {
            for record in records.iter_mut().filter(|record| text(record, "id") == id) {
                record[name] = value.clone();
            }
        });
        Ok(self.find(list, id)?.to_string())
    }

    fn remove(&mut self, list: &str, id: &str) -> Result<String, String> {
        let removed = self.find(list, id)?.to_string();
        self.edit(list, |records| {
            records.retain(|record| text(record, "id") != id)
        });
        Ok(format!("done: {removed}"))
    }

    fn add(&mut self, list: &str, letter: char, mut record: Value) -> String {
        self.next += 1;
        record["id"] = json!(format!("{letter}-{}", self.next));
        let added = record.to_string();
        self.edit(list, |records| records.push(record));
        added
    }

    fn free(&self, book: &Value) -> i64 {
        let lent = self
            .records("loans")
            .iter()
            .filter(|loan| loan["bookId"] == book["id"])
            .count();
        number(book, "copies") - i64::try_from(lent).unwrap_or(i64::MAX)
    }

    /// Records that refer to a book or a member, with their names.
    fn linked(&self, list: &str, values: &Value) -> String {
        let records: Vec<_> = self
            .records(list)
            .iter()
            .filter(|record| {
                ["bookId", "memberId"].iter().all(|name| {
                    values
                        .get(*name)
                        .is_none_or(|asked| record.get(*name) == Some(asked))
                }) && (values["late"] != json!(true) || number(record, "daysLeft") < 0)
            })
            .map(|record| {
                let mut record = record.clone();
                let book = self
                    .find("books", text(&record, "bookId"))
                    .map(|book| book["title"].clone());
                let member = self
                    .find("members", text(&record, "memberId"))
                    .map(|member| member["name"].clone());
                record["book"] = book.unwrap_or_default();
                record["member"] = member.unwrap_or_default();
                record
            })
            .collect();
        Value::Array(records).to_string()
    }

    /// Executes an action, like a real application would.
    pub fn run(&mut self, action: &str, values: &Values) -> Result<String, String> {
        let given = Value::Object(values.clone());
        let own = |name: &str| text(&given, name).to_string();
        match action {
            "list_books" => {
                let only_free = given["available"] == json!(true);
                let books: Vec<_> = self
                    .records("books")
                    .iter()
                    .filter(|book| matches(book, &["title", "author"], &own("query")))
                    .map(|book| {
                        let mut book = book.clone();
                        book["free"] = json!(self.free(&book));
                        book
                    })
                    .filter(|book| !only_free || number(book, "free") > 0)
                    .collect();
                Ok(Value::Array(books).to_string())
            }
            "list_members" => Ok(Value::Array(
                self.records("members")
                    .iter()
                    .filter(|member| matches(member, &["name"], &own("query")))
                    .cloned()
                    .collect(),
            )
            .to_string()),
            "list_loans" => Ok(self.linked("loans", &given)),
            "list_reservations" => Ok(self.linked("reservations", &given)),
            "read_statistics" => Ok(json!({
                "books": self.records("books").len(),
                "members": self.records("members").len(),
                "loans": self.records("loans").len(),
                "lateLoans": self.records("loans").iter().filter(|loan| number(loan, "daysLeft") < 0).count(),
            })
            .to_string()),
            "add_book" => {
                let copies = given.get("copies").cloned().unwrap_or(json!(1));
                Ok(self.add("books", 'b', json!({ "title": own("title"), "author": own("author"), "copies": copies })))
            }
            "add_member" => Ok(self.add(
                "members",
                'm',
                json!({ "name": own("name"), "email": own("email"), "suspended": false }),
            )),
            "update_copies" => self.change("books", &own("bookId"), "copies", given["copies"].clone()),
            "update_email" => self.change("members", &own("memberId"), "email", given["email"].clone()),
            "suspend_member" => self.change("members", &own("memberId"), "suspended", json!(true)),
            "restore_member" => self.change("members", &own("memberId"), "suspended", json!(false)),
            "delete_book" => self.remove("books", &own("bookId")),
            "return_book" => self.remove("loans", &own("loanId")),
            "cancel_reservation" => self.remove("reservations", &own("reservationId")),
            "send_reminder" => {
                self.find("loans", &own("loanId"))?;
                Ok("the reminder is sent".into())
            }
            "lend_book" => {
                let member = self.find("members", &own("memberId"))?;
                if member["suspended"] == json!(true) {
                    return Err(format!("{} is suspended and cannot borrow", text(member, "name")));
                }
                let book = self.find("books", &own("bookId"))?;
                if self.free(book) < 1 {
                    return Err(format!("no copy of {} is free", text(book, "title")));
                }
                let days = given.get("days").cloned().unwrap_or(json!(LOAN_DAYS));
                Ok(self.add(
                    "loans",
                    'l',
                    json!({ "bookId": own("bookId"), "memberId": own("memberId"), "daysLeft": days }),
                ))
            }
            "extend_loan" => {
                let left = number(self.find("loans", &own("loanId"))?, "daysLeft");
                let days = left + number(&given, "days");
                self.change("loans", &own("loanId"), "daysLeft", json!(days))
            }
            "reserve_book" => {
                self.find("books", &own("bookId"))?;
                self.find("members", &own("memberId"))?;
                Ok(self.add(
                    "reservations",
                    'r',
                    json!({ "bookId": own("bookId"), "memberId": own("memberId") }),
                ))
            }
            _ => Err(format!("unknown action {action}")),
        }
    }
}
