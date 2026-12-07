use exo_rpc::discord_chat_types::{DiscordProfile, DiscordProfileReply};

const RAW_PROFILE: &str = r#"{
  "user": {
    "id": "80351110224678912",
    "username": "moonlight",
    "global_name": "Mo",
    "avatar": "a_6c3f0a1b",
    "bio": "profile bio",
    "banner": "b_9d2e4f5a",
    "accent_color": 12054271,
    "bot": false,
    "avatar_decoration_data": {
      "asset": "a_1f0b2c3d",
      "sku_id": "1203528353980448779"
    },
    "collectibles": {
      "nameplate": {
        "sku_id": "1210541071216517160",
        "asset": "nameplates/nameplates/original_2024/nameplate_original_2024",
        "label": "Original",
        "palette": "violet"
      }
    },
    "display_name_styles": {
      "font_id": 8,
      "effect_id": 2,
      "colors": [16711680, 255]
    },
    "primary_guild": {
      "identity_guild_id": "1090811104",
      "identity_enabled": true,
      "tag": "EXO",
      "badge": "e5f1c8a2"
    }
  },
  "user_profile": {
    "bio": "sheet bio",
    "pronouns": "they/them",
    "banner": "b_9d2e4f5a",
    "theme_colors": [4368878, 10332287],
    "widgets": [
      {
        "kind": "games",
        "title": "Game Collection",
        "cover": "https://cdn.discordapp.com/app-assets/1/cover.png",
        "covers": ["https://cdn.discordapp.com/app-assets/1/a.png"],
        "lines": ["Played 42 hours"],
        "more": "See all"
      }
    ]
  },
  "connected_accounts": [
    {
      "type": "steam",
      "id": "76561198000000000",
      "name": "Mo",
      "verified": true,
      "created_at": "2019-03-04T05:06:07+00:00"
    }
  ],
  "mutual_friends_count": 3
}"#;

const RAW_REPLY: &str = r#"{
  "ok": true,
  "profile": {
    "user": { "id": "80351110224678912", "username": "moonlight", "avatar": null, "bot": false }
  },
  "extras": {
    "roles": [],
    "presence": null,
    "voice": null,
    "relationship": 1,
    "friendSince": 1551675967000
  }
}"#;

#[test]
fn raw_profile_body_yields_decoration_nameplate_style_and_guild_tag() {
    let profile: DiscordProfile = serde_json::from_str(RAW_PROFILE).expect("raw profile body");
    let look = profile.user.look().expect("look from raw body");

    let decoration = look.decoration.as_ref().expect("decoration");
    assert_eq!(decoration.asset, "a_1f0b2c3d");
    assert_eq!(decoration.sku_id.as_deref(), Some("1203528353980448779"));

    let nameplate = look.nameplate.as_ref().expect("nameplate");
    assert_eq!(nameplate.sku_id, "1210541071216517160");
    assert_eq!(nameplate.palette.as_deref(), Some("violet"));

    let style = look.name_style.as_ref().expect("name style");
    assert_eq!(style.font, 8);
    assert_eq!(style.effect, 2);
    assert_eq!(style.colors, vec![16711680, 255]);

    let tag = look.tag.as_ref().expect("primary guild tag");
    assert_eq!(tag.guild_id, "1090811104");
    assert_eq!(tag.tag, "EXO");
    assert_eq!(tag.badge.as_deref(), Some("e5f1c8a2"));
}

#[test]
fn profile_without_look_data_yields_no_look() {
    let body = r#"{"user":{"id":"1","username":"plain","bot":false}}"#;
    let profile: DiscordProfile = serde_json::from_str(body).expect("plain body");
    assert!(profile.user.look().is_none());
}

#[test]
fn disabled_primary_guild_is_not_shown_as_a_tag() {
    let body = r#"{"user":{"id":"1","username":"plain","primary_guild":{"identity_guild_id":"5","identity_enabled":false,"tag":"EXO"}}}"#;
    let profile: DiscordProfile = serde_json::from_str(body).expect("disabled tag body");
    assert!(profile.user.look().is_none());
}

#[test]
fn profile_widgets_and_connection_dates_deserialize() {
    let profile: DiscordProfile = serde_json::from_str(RAW_PROFILE).expect("raw profile body");

    let widgets = profile
        .user_profile
        .as_ref()
        .map(|p| p.widgets.as_slice())
        .unwrap_or(&[]);
    assert_eq!(widgets.len(), 1);
    assert_eq!(widgets[0].kind, "games");
    assert_eq!(widgets[0].title, "Game Collection");
    assert_eq!(widgets[0].covers.len(), 1);
    assert_eq!(widgets[0].more.as_deref(), Some("See all"));

    let account = profile.connected_accounts.first().expect("connection");
    assert_eq!(account.kind, "steam");
    assert_eq!(
        account.created_at.as_deref(),
        Some("2019-03-04T05:06:07+00:00")
    );
    assert!(account.verified);
}

#[test]
fn profile_reply_carries_friends_since() {
    let reply: DiscordProfileReply = serde_json::from_str(RAW_REPLY).expect("profile reply");
    assert!(reply.ok);
    let extras = reply.extras.as_ref().expect("extras");
    assert_eq!(extras.relationship, Some(1));
    assert_eq!(extras.friend_since, Some(1551675967000));
}

#[test]
fn profile_reply_without_friends_since_stays_empty() {
    let body = r#"{"ok":true,"extras":{"relationship":0}}"#;
    let reply: DiscordProfileReply = serde_json::from_str(body).expect("reply");
    assert_eq!(reply.extras.as_ref().and_then(|e| e.friend_since), None);
}
