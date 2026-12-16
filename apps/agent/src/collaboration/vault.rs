//! `vault_fill` types at the arbiter so the secret never reaches the model; `vault_put`'s `secret` is redacted before the journal or ledger.
use super::Collaboration;
use crate::tools::Running;
use cubebot_protocol::{
    runtime::{VaultFill, VaultPut},
    terminal::Outcome,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fill {
    item: String,
    field: cubebot_protocol::runtime::VaultField,
    #[serde(default)]
    amount: Option<String>,
}

pub fn definitions(desktop: bool) -> Vec<cubebot_providers::Tool> {
    let tool = cubebot_providers::Tool::strict;
    let text = |description: &str| json!({"type":"string","description":description});
    let nullable = |description: &str| json!({"type":["string","null"],"description":description});
    let mut tools = vec![
        tool(
            "vault_list",
            "List the logins, secrets and payment cards in your vault: id, kind, name, site and username, and a card's last four digits, never a secret or card number. Fill one with vault_fill instead of asking a person for it. A secret with a site can be used by your apps without anyone reading it: the app calls cubebot.fetch(url, { headers }) with {{vault:name}} where the secret goes, and the platform sends it to that site only. Such a secret cannot be typed with vault_fill.",
            json!({}),
        ),
        tool(
            "vault_put",
            "Save a password or secret you created, such as for a new account, in your own vault to fill later. An item with the same name is replaced. Only printable ASCII and spaces can be filled.",
            json!({
                "kind":{"type":"string","enum":["login","secret"],"description":"login has a site, a username and the password as secret."},
                "name":text("A short name, such as GitHub."),
                "site":nullable("A login's domain, such as github.com. For a secret, the one host your apps may send it to, such as api.example.com, or null."),
                "username":nullable("A login's username; null for a secret."),
                "secret":text("The password or secret value."),
            }),
        ),
    ];
    tools.extend(desktop.then(|| tool(
        "vault_fill",
        "Type one field of a vault item at the desktop's keyboard focus without seeing it. Click the field first, then take a screenshot to check. A login types only while the focused browser page is on its own site. A card first needs a person to approve the payment: the first card fill on a checkout page asks them and types nothing, then end your turn with a short note; a new message tells you when they approve or decline, and the approval covers that card on that site for 15 minutes. The card number shows on the page once typed, so never copy, repeat or save it anywhere. If the bank then asks for a 3-D Secure check, call request_login for the site so a person completes it.",
        json!({
            "item":text("The item's id from vault_list."),
            "field":{"type":"string","enum":["username","secret","holder","number","expiry","expiry_month","expiry_year","cvc"],"description":"A login or secret fills username or secret, the password or value. A card fills holder, number, expiry as MM/YY, expiry_month as MM, expiry_year as YYYY, or cvc."},
            "amount":nullable("For a card: the total you are about to pay with its currency exactly as the page shows it, such as 49.90 BRL; null otherwise."),
        }),
    )));
    tools
}

/// Unparsed `vault_put` text is dropped whole, since it may hold the secret.
pub fn redacted(name: &str, mut input: Value) -> Value {
    if name != "vault_put" {
        return input;
    }
    let Some(object) = input.as_object_mut() else {
        return json!("[redacted]");
    };
    if let Some(secret) = object.get_mut("secret") {
        *secret = json!("[redacted]");
    }
    input
}

impl Collaboration {
    pub(super) fn vault(
        &self,
        name: &str,
        id: Uuid,
        input: &Value,
    ) -> Option<Result<Running<'_>, String>> {
        let running: Running<'_> = match name {
            "vault_list" => Box::pin(self.list()),
            "vault_fill" => {
                let fill = Fill::deserialize(input).ok().and_then(|fill| {
                    Some(VaultFill {
                        item: Uuid::parse_str(&fill.item).ok()?,
                        field: fill.field,
                        page: None,
                        amount: fill.amount,
                        turn: Some(self.turn),
                        call: Some(id),
                    })
                });
                let Some(mut fill) = fill else {
                    return Some(Err(
                        "item is an id from vault_list and field is one of the fields the tool lists"
                            .into(),
                    ));
                };
                Box::pin(async move {
                    fill.page = crate::tools::browser::focused_page().await;
                    let client = self.client.as_ref();
                    let sent = match client {
                        Some(client) => client.vault_fill(&fill).await,
                        None => Err(crate::control::Error::Unavailable(None)),
                    };
                    filled(sent)
                })
            }
            "vault_put" => {
                let Ok(put) = VaultPut::deserialize(input) else {
                    return Some(Err(
                        "kind, name, site, username and secret are required".into()
                    ));
                };
                Box::pin(async move {
                    let sent = match &self.client {
                        Some(client) => client.vault_put(&put).await,
                        None => Err(crate::control::Error::Unavailable(None)),
                    };
                    reported(sent, &format!("Saved {} in your vault.", put.name))
                })
            }
            _ => return None,
        };
        Some(Ok(running))
    }

    async fn list(&self) -> Outcome {
        let listed = match &self.client {
            Some(client) => client.vault().await,
            None => Err(crate::control::Error::Unavailable(None)),
        };
        match listed {
            Ok(items) => Outcome::Exited {
                code: Some(0),
                output: serde_json::to_string(&items).unwrap_or_default(),
            },
            Err(_) => Outcome::Exited {
                code: None,
                output: "The orchestrator did not answer; try again.".into(),
            },
        }
    }
}

fn filled(sent: Result<Result<bool, String>, crate::control::Error>) -> Outcome {
    match sent {
        Ok(Ok(false)) => Outcome::Exited {
            code: Some(0),
            output: "A person was asked to approve this card payment; nothing was typed. End this turn now with a short note and leave the checkout page open; a new message tells you when they approve or decline.".into(),
        },
        Ok(Ok(true)) => reported(
            Ok(Ok(())),
            "Typed at the keyboard focus; take a screenshot to check.",
        ),
        Ok(Err(reason)) => reported(Ok(Err(reason)), ""),
        Err(error) => reported(Err(error), ""),
    }
}

fn reported(sent: Result<Result<(), String>, crate::control::Error>, done: &str) -> Outcome {
    let (code, output) = match sent {
        Ok(Ok(())) => (Some(0), done.to_owned()),
        Ok(Err(reason)) => (Some(1), format!("Refused: {reason}.")),
        Err(_) => (
            None,
            "The orchestrator did not answer; it may or may not have happened.".into(),
        ),
    };
    Outcome::Exited { code, output }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_put_secret_is_redacted() {
        let put =
            json!({"kind":"secret","name":"key","site":null,"username":null,"secret":"hunter2"});
        let kept = redacted("vault_put", put);
        assert_eq!(kept["secret"], "[redacted]");
        assert_eq!(kept["name"], "key");
        assert_eq!(
            redacted("vault_put", json!("{\"secret\":\"hun")),
            "[redacted]"
        );
        let other = json!({"secret":"not a vault call"});
        assert_eq!(redacted("run_command", other.clone()), other);
    }
}
