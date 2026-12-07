//! Control-socket handler for `Request::Demo` (`tick`, `set`, `stats`),
//! active only inside the demo app.

use super::super::protocol::{Call, ErrorCode, Response, demo};

fn clamp_tick_steps(steps: u32) -> u32 {
    steps.clamp(1, crate::demo::MAX_TICK_STEPS)
}

pub(super) fn serve(call: Call<demo::DemoOp>) -> Response {
    if !crate::demo::active() {
        return Response::error(
            ErrorCode::Unsupported,
            "Demo control commands apply only inside a running demo app",
        );
    }
    match call.op {
        demo::DemoOp::Tick { steps } => {
            let steps = clamp_tick_steps(steps);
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

#[cfg(test)]
mod tests {
    use super::clamp_tick_steps;
    use crate::demo::MAX_TICK_STEPS;

    #[test]
    fn tick_steps_are_bounded_on_the_control_handler() {
        assert_eq!(clamp_tick_steps(0), 1);
        assert_eq!(clamp_tick_steps(42), 42);
        assert_eq!(clamp_tick_steps(MAX_TICK_STEPS), MAX_TICK_STEPS);
        assert_eq!(clamp_tick_steps(u32::MAX), MAX_TICK_STEPS);
    }
}
