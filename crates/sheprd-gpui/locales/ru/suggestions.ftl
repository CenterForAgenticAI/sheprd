# Предложения: что приложение предлагает сделать дальше вне какого-либо запроса.

suggestions-away-title = Спросить агента, что требует вашего внимания дальше
suggestions-away-reason = { $hours ->
    [1] Вас не было час
    [one] Вас не было { $hours } час
    [few] Вас не было { $hours } часа
   *[other] Вас не было { $hours } часов
}
suggestions-away-prompt = Расскажи, что мне нужно сделать дальше, посмотрев на все pull request'ы, над которыми я работал за последний день, и на то, что их блокирует.
suggestions-usage-title = Посмотреть использование
suggestions-usage-reason = Сегодняшние токены в { $times }× больше обычного дня
suggestions-start-agent = Запустить { $agent }
suggestions-start = Запустить агента
suggestions-open = Открыть { $panel }
suggestions-later = Позже
suggestions-later-hint = Скрыть на 4 часа
suggestions-dismiss = Скрыть
suggestions-dismiss-hint = Скрыть; сегодня это больше не будет предлагаться
suggestions-prompt-quote = «{ $prompt }»
suggestions-starting = Запуск { $agent }…
suggestions-no-agent = На этом устройстве нет агента, который может начать чат
suggestions-panel-no-bar = { $panel } отображается на панели активности; включите его в «Настройки > Боковая панель» или выйдите из режима zen
suggestions-panel-hidden = { $panel } выключен; включите его в «Настройки > Боковая панель»
suggestions-chip = { $count ->
    [1] Одно предложение ждёт вас
    [one] { $count } предложение ждёт вас
    [few] { $count } предложения ждут вас
    [many] { $count } предложений ждут вас
   *[other] { $count } предложений ждут вас
}
suggestions-list-title = Предложения
