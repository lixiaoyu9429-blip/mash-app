use super::*;

impl SidecarClient {
    pub(crate) fn inspect_free_quest(&mut self) -> Result<QuestFrame, CvError> {
        let req = request(SidecarCommand::InspectFreeQuest, serde_json::json!({}))?;
        let response = self.send_recv_with_timeout(&req, RECOVERABLE_OCR_COMMAND_TIMEOUT)?;
        if let Some(error) = response.get("error").and_then(|value| value.as_str()) {
            return Err(CvError::Other(error.to_owned()));
        }
        serde_json::from_value(response).map_err(|error| {
            CvError::Other(format!("invalid inspect_free_quest response: {error}"))
        })
    }
}
