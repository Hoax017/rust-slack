//! Public channels, user groups and Slack Connect organisations.
use super::*;
use crate::directory::{
    DirChannel, DirGroup, DirOrg, DirectoryRequest, DirectoryTab, DirectoryUpdate,
};
use std::collections::BTreeMap;

pub(super) async fn run(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    request: DirectoryRequest,
) {
    let update = match request {
        DirectoryRequest::List(tab) => {
            let listed = match tab {
                // Already known by the app.
                DirectoryTab::People => return,
                DirectoryTab::Channels => channels(api).await.map(DirectoryUpdate::Channels),
                DirectoryTab::Groups => groups(api).await.map(DirectoryUpdate::Groups),
                DirectoryTab::External => external(api, session, tx)
                    .await
                    .map(DirectoryUpdate::External),
            };
            BackendUpdate::Directory(
                listed.unwrap_or_else(|e| DirectoryUpdate::Failed(tab, format!("{e:#}"))),
            )
        }
        DirectoryRequest::Join { channel_id } => {
            let joined = api
                .post("conversations.join", json!({ "channel": channel_id }))
                .await;
            match joined {
                Ok(body) => {
                    match parse_channel(&body["channel"], &session.me, &session.users) {
                        Some(c) => BackendUpdate::OpenChannel(Box::new(c)),
                        None => return,
                    }
                }
                Err(e) => BackendUpdate::Error(format!("{e:#}")),
            }
        }
    };
    let _ = tx.send(update).await;
}

async fn all_channels(api: &Api) -> Result<Vec<Value>> {
    api.paged(
        "conversations.list",
        "channels",
        &[
            ("types", "public_channel,private_channel"),
            ("exclude_archived", "true"),
        ],
    )
    .await
}

fn channel(v: &Value) -> Option<DirChannel> {
    Some(DirChannel {
        id: v["id"].as_str()?.to_string(),
        name: v["name"].as_str()?.to_string(),
        private: v["is_private"].as_bool() == Some(true),
        members: v["num_members"].as_u64().unwrap_or(0),
        joined: v["is_member"].as_bool() == Some(true),
        purpose: v["purpose"]["value"].as_str().unwrap_or("").replace('\n', " "),
    })
}

async fn channels(api: &Api) -> Result<Vec<DirChannel>> {
    let mut list: Vec<DirChannel> = all_channels(api).await?.iter().filter_map(channel).collect();
    // The busiest first.
    list.sort_by(|a, b| b.members.cmp(&a.members).then_with(|| a.name.cmp(&b.name)));
    Ok(list)
}

async fn groups(api: &Api) -> Result<Vec<DirGroup>> {
    let body = api
        .get(
            "usergroups.list",
            &[("include_users", "true"), ("include_disabled", "true")],
        )
        .await?;
    let mut list: Vec<DirGroup> = body["usergroups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| {
            Some(DirGroup {
                id: g["id"].as_str()?.to_string(),
                name: g["name"].as_str()?.to_string(),
                handle: g["handle"].as_str().unwrap_or("").to_string(),
                members: g["users"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|u| u.as_str().map(str::to_string))
                    .collect(),
                disabled: g["date_delete"].as_u64().unwrap_or(0) > 0,
            })
        })
        .collect();
    list.sort_by_cached_key(|g| g.name.to_lowercase());
    Ok(list)
}

/// The organisations of a shared conversation, other than `my_team`.
fn other_teams(v: &Value, my_team: &str, users: &HashMap<String, UserProfile>) -> Vec<String> {
    let mut teams: Vec<String> = ["connected_team_ids", "shared_team_ids"]
        .iter()
        .filter_map(|k| v[*k].as_array())
        .flatten()
        .filter_map(|t| t.as_str().map(str::to_string))
        .collect();
    // A direct message says it through the other person.
    if let Some(peer) = v["user"].as_str().and_then(|u| users.get(u)) {
        teams.push(peer.team.clone());
    }
    teams.retain(|t| !t.is_empty() && t != my_team);
    teams.sort();
    teams.dedup();
    teams
}

async fn external(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
) -> Result<Vec<DirOrg>> {
    let auth = api.get("auth.test", &[]).await?;
    let my_team = auth["team_id"].as_str().context("no team_id")?.to_string();
    let mut all = all_channels(api).await?;
    all.extend(
        api.paged(
            "users.conversations",
            "channels",
            &[("types", "im,mpim"), ("exclude_archived", "true")],
        )
        .await?,
    );
    let mut orgs: BTreeMap<String, Vec<(String, String, bool)>> = BTreeMap::new();
    for v in &all {
        let Some(id) = v["id"].as_str() else { continue };
        let is_im = v["is_im"].as_bool() == Some(true);
        let peer_team = v["user"].as_str().and_then(|u| session.users.get(u));
        let external_peer = peer_team.is_some_and(|p| !p.team.is_empty() && p.team != my_team);
        if v["is_ext_shared"].as_bool() != Some(true) && !external_peer {
            continue;
        }
        let mut teams = other_teams(v, &my_team, &session.users);
        if teams.is_empty() {
            // The list does not always say with whom: ask for this one.
            let info = api.get("conversations.info", &[("channel", id)]).await?;
            teams = other_teams(&info["channel"], &my_team, &session.users);
        }
        let joined = is_im
            || v["is_mpim"].as_bool() == Some(true)
            || v["is_member"].as_bool() == Some(true);
        let name = parse_channel(v, &session.me, &session.users)
            .map_or_else(|| id.to_string(), |c| c.name);
        for team in teams {
            orgs.entry(team)
                .or_default()
                .push((id.to_string(), name.clone(), joined));
        }
    }
    let mut list = Vec::new();
    let mut icons = Vec::new();
    for (team, conversations) in orgs {
        let info = api.get("team.info", &[("team", &team)]).await.ok();
        let name = info
            .as_ref()
            .and_then(|i| i["team"]["name"].as_str())
            .unwrap_or(&team)
            .to_string();
        if let Some(url) = info
            .as_ref()
            .and_then(|i| i["team"]["icon"]["image_88"].as_str())
        {
            icons.push((DirOrg::icon_key(&team), url.to_string()));
        }
        list.push(DirOrg {
            id: team,
            name,
            conversations,
        });
    }
    download(api, tx, icons);
    list.sort_by_cached_key(|o| o.name.to_lowercase());
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_conversation_names_the_other_organisations() {
        let mut peer = UserProfile::fallback("U9");
        peer.team = "T2".into();
        let users = HashMap::from([("U9".to_string(), peer)]);
        let shared = json!({"connected_team_ids": ["T1", "T3"], "shared_team_ids": ["T3"]});
        assert_eq!(other_teams(&shared, "T1", &users), ["T3"]);
        assert_eq!(other_teams(&json!({"user": "U9"}), "T1", &users), ["T2"]);
        assert!(other_teams(&json!({}), "T1", &users).is_empty());
    }
}
