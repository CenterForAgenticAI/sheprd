# Использование плана Doubao в панели использования.

## Отчёт: окна Coding Plan и Agent Plan. Способ входа, например sso,
## оставлен как его сообщает arkcli.

# Окно плана, отличного от личного Coding Plan: $plan — agent
# (Agent Plan), team (командный Coding Plan) или agent-team (командный
# Agent Plan); $period — session (пять часов), weekly или monthly.
usage-doubao-window = { $plan ->
        [agent] Agent
        [team] Team
       *[agent-team] Agent team
    } { $period ->
        [session] 5 часов
        [weekly] неделя
       *[monthly] месяц
    }
