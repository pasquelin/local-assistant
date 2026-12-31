//! Trial 2: an engine without a model asks for an approval with correctable values, through ACP.
use agent_client_protocol::{
    Agent, Client, Result, Stdio,
    v1::{
        ConnectionTo, Responder,
        schema::{
            AgentCapabilities, ContentBlock, ContentChunk, CreateElicitationRequest,
            ElicitationAction, ElicitationFormMode, ElicitationSchema, ElicitationSessionScope,
            InitializeRequest, InitializeResponse, IntegerPropertySchema, NewSessionRequest,
            NewSessionResponse, PromptRequest, PromptResponse, SessionId, SessionNotification,
            SessionUpdate, StopReason, StringPropertySchema, TextContent,
        },
    },
};

/// The values that a model would propose. The person corrects them in the card.
fn card(session: &SessionId) -> CreateElicitationRequest {
    let schema = ElicitationSchema::new()
        .title("Extend a loan".to_string())
        .property(
            "book",
            StringPropertySchema::new()
                .title("Book".to_string())
                .default_value("Dune".to_string()),
            true,
        )
        .property(
            "days",
            IntegerPropertySchema::new()
                .title("Days".to_string())
                .minimum(1)
                .maximum(30)
                .default_value(10),
            true,
        );
    CreateElicitationRequest::new(
        ElicitationFormMode::new(ElicitationSessionScope::new(session.clone()), schema),
        "Extend the loan of Marie Durand?",
    )
}

async fn answer(
    request: PromptRequest,
    connection: &ConnectionTo<Client>,
) -> Result<PromptResponse> {
    let reply = connection
        .send_request(card(&request.session_id))
        .block_task()
        .await?;
    let text = match reply.action {
        ElicitationAction::Accept(accepted) => {
            format!(
                "accepted {}",
                serde_json::to_string(&accepted.content).unwrap_or_default()
            )
        }
        // Without a clear yes, the answer is no.
        _ => "refused".to_string(),
    };
    connection.send_notification(SessionNotification::new(
        request.session_id,
        SessionUpdate::AgentMessageChunk(ContentChunk::new(ContentBlock::Text(TextContent::new(
            text,
        )))),
    ))?;
    Ok(PromptResponse::new(StopReason::EndTurn))
}

#[tokio::main]
async fn main() -> Result<()> {
    Agent
        .v1()
        .name("trial-approval")
        .on_receive_request(
            async move |request: InitializeRequest, responder, _connection| {
                responder.respond(
                    InitializeResponse::new(request.protocol_version)
                        .agent_capabilities(AgentCapabilities::new()),
                )
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_request: NewSessionRequest, responder, _connection| {
                responder.respond(NewSessionResponse::new("trial"))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: PromptRequest,
                        responder: Responder<PromptResponse>,
                        connection: ConnectionTo<Client>| {
                // In its own task: the connection must stay free to receive the reply of the card.
                let link = connection.clone();
                connection.spawn(async move {
                    responder.respond_with_result(answer(request, &link).await)
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_to(Stdio::new())
        .await
}
