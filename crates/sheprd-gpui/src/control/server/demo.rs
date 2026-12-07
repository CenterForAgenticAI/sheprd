//! Control-socket handler for `Request::Demo` (`tick`, `set`, `stats`),
//! active only inside the demo app.

use super::super::protocol::{Call, ErrorCode, Response, demo};

pub(super) fn serve(call: Call<demo::DemoOp>) -> Response {
    if !crate::demo::active() {
        return Response::error(
            ErrorCode::Unsupported,
            "Demo control commands apply only inside a running demo app",
        );
    }
    match call.op {
        demo::DemoOp::Tick { steps } => {
            let steps = steps.max(1);
            let ticks = crate::demo::tick(steps);
            Response::Demo {
                reply: demo::Reply::Ticked { steps, ticks },
            }
        }
        demo::DemoOp::Set { agent, state } => {
            let Some(parsed) = sheprd_demo::AgentState::parse(&state) else {
                return Response::error(
                    ErrorCode::InvalidRequest,
                    format!(
                        "Unknown agent state {state:?}; expected working|blocked|done|idle|failed"
                    ),
                );
            };
            let matched = crate::demo::set_agent_state(&agent, parsed);
            Response::Demo {
                reply: demo::Reply::AgentSet {
                    agent,
                    state: parsed.name().to_owned(),
                    matched,
                },
            }
        }
        demo::DemoOp::Stats => match crate::demo::stats() {
            Some(stats) => Response::Demo {
                reply: demo::Reply::Stats(Box::new(stats)),
            },
            None => Response::error(ErrorCode::Unsupported, "Demo stats unavailable"),
        },
    }
}
