//! Every compiled-in connector. Adding one is its file and one line here.
use crate::Connector;

/// In the order the console lists them: the most useful first.
static ALL: &[&dyn Connector] = &[
    &crate::email::Email,
    &crate::google::Google,
    &crate::microsoft::Microsoft,
    &crate::dav::Dav,
    &crate::github::Github,
    &crate::gitea::Gitea,
    &crate::gitlab::Gitlab,
    &crate::notion::Notion,
    &crate::slack::Slack,
    &crate::telegram::Telegram,
    &crate::matrix::Matrix,
    &crate::http_api::HttpApi,
    &crate::web_search::WebSearch,
    &crate::linear::Linear,
    &crate::devin::Devin,
    &crate::sentry::Sentry,
    &crate::atlassian::Atlassian,
    &crate::asana::Asana,
    &crate::todoist::Todoist,
    &crate::trello::Trello,
    &crate::airtable::Airtable,
    &crate::hubspot::Hubspot,
    &crate::discord::Discord,
    &crate::readwise::Readwise,
    &crate::whoop::Whoop,
    &crate::giphy::Giphy,
    &crate::rss::Rss,
    &crate::calendly::Calendly,
    &crate::home_assistant::HomeAssistant,
    &crate::proxmox::Proxmox,
    &crate::prometheus::Prometheus,
    &crate::portainer::Portainer,
    &crate::nextcloud::Nextcloud,
    &crate::paperless::Paperless,
    &crate::dropbox::Dropbox,
    &crate::immich::Immich,
    &crate::cal_com::CalCom,
    &crate::zoom::Zoom,
    &crate::stripe::Stripe,
    &crate::ntfy::Ntfy,
    &crate::pushover::Pushover,
    &crate::gotify::Gotify,
    &crate::sql::Sql,
    &crate::s3::S3,
    &crate::sftp::Sftp,
];

pub fn all() -> &'static [&'static dyn Connector] {
    ALL
}

pub fn find(id: &str) -> Option<&'static dyn Connector> {
    ALL.iter()
        .copied()
        .find(|connector| connector.manifest().id == id)
}
