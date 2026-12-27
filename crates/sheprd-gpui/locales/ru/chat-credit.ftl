# Plan credit along the composer's foot. $amount is a share of the plan's
# five-hour window, such as 0.8%, or while the plan is not yet measured an
# API price, such as $0.42.
chat-credit-per-prompt = { $amount }/запрос
chat-credit-chat = { $amount } этот чат
chat-credit-hour = { $amount } за последний час
# The line's tooltip, one sentence per line. $model is a model's id, such
# as claude-opus-5-5; $dollars is an API price; $spans counts the stretches
# between two plan reads that measured it.
chat-credit-hint-prompt = Около { $amount } за запрос с { $model }
chat-credit-hint-chat = Этот чат использовал { $amount } ({ $dollars } по ценам API)
chat-credit-hint-hour = За последний час использовано { $amount }
chat-credit-hint-measured = Измерено по 5-часовому окну вашего тарифа за { $spans } промежутков между чтениями.
chat-credit-hint-partly = Среднее по тарифу измерено за { $spans } промежутков; эта модель и уровень мышления пока оценочные.
chat-credit-hint-estimated = Оценено по ценам API, пока Sheprd не прочитает использование вашего тарифа достаточное число раз.
# Above the composer: a model suggested for the draft. $model is the
# model's name, such as Sonnet; $factor how much credit it uses against
# the current one, such as 0.3× or ~2.1× while estimated.
chat-credit-suggest-light = Лёгкая задача: { $model } скорее всего справится, при { $factor } кредита.
chat-credit-suggest-deep = Глубокая работа: { $model } может справиться лучше, при { $factor } кредита.
chat-credit-suggest-use = Использовать { $model }


chat-credit-unsupported = использование: провайдер не поддерживается
chat-credit-plan-collecting = сбор данных об использовании тарифа
chat-credit-day = 24 ч { $amount }
chat-credit-day-hour = { $time } · { $amount }
chat-credit-day-now = сейчас · { $amount }
chat-credit-pace = { $window ->
    [weekly] используется { $rate } недельного кредита
    [monthly] используется { $rate } месячного кредита
    [daily] используется { $rate } дневного кредита
   *[session] используется { $rate } кредита за 5 ч
}
chat-credit-pace-out = { $window ->
    [weekly] используется { $rate } недельного кредита (закончится через { $runs_out })
    [monthly] используется { $rate } месячного кредита (закончится через { $runs_out })
    [daily] используется { $rate } дневного кредита (закончится через { $runs_out })
   *[session] используется { $rate } кредита за 5 ч (закончится через { $runs_out })
}
chat-credit-pace-spent = { $window ->
    [weekly] недельный кредит израсходован (сбросится через { $resets_in })
    [monthly] месячный кредит израсходован (сбросится через { $resets_in })
    [daily] дневной кредит израсходован (сбросится через { $resets_in })
   *[session] кредит за 5 ч израсходован (сбросится через { $resets_in })
}
chat-credit-hint-chat-tokens = Этот чат израсходовал { $amount }
chat-credit-hint-pace = { $window ->
    [weekly] Вы расходуете { $rate } — это темп недельного кредита; хватит до сброса через { $resets_in }.
    [monthly] Вы расходуете { $rate } — это темп месячного кредита; хватит до сброса через { $resets_in }.
    [daily] Вы расходуете { $rate } — это темп дневного кредита; хватит до сброса через { $resets_in }.
   *[session] Вы расходуете { $rate } — это темп кредита за 5 часов; хватит до сброса через { $resets_in }.
}
chat-credit-hint-pace-out = { $window ->
    [weekly] Вы расходуете { $rate } — это темп недельного кредита; он закончится через { $runs_out } (сброс через { $resets_in }).
    [monthly] Вы расходуете { $rate } — это темп месячного кредита; он закончится через { $runs_out } (сброс через { $resets_in }).
    [daily] Вы расходуете { $rate } — это темп дневного кредита; он закончится через { $runs_out } (сброс через { $resets_in }).
   *[session] Вы расходуете { $rate } — это темп кредита за 5 часов; он закончится через { $runs_out } (сброс через { $resets_in }).
}
chat-credit-hint-pace-spent = { $window ->
    [weekly] Недельный кредит израсходован; сброс через { $resets_in }.
    [monthly] Месячный кредит израсходован; сброс через { $resets_in }.
    [daily] Дневной кредит израсходован; сброс через { $resets_in }.
   *[session] Кредит за 5 часов израсходован; сброс через { $resets_in }.
}
chat-credit-hint-plan = Читается напрямую из окон использования вашего тарифа.
chat-credit-hint-tokens = Показано использование токенов без стоимости, потому что для этой модели ещё нет цены API.
chat-credit-hint-unsupported = Этот провайдер пока не сообщает об использовании тарифа.
