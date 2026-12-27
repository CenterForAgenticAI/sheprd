# Использование плана Bifrost в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-bifrost-setting-api-key = Ваш виртуальный ключ Bifrost (vk-…) со страницы Virtual Keys шлюза. Он отправляется в заголовке x-bf-vk только на base_url.
usage-bifrost-setting-base-url = URL вашего шлюза Bifrost, например https://bifrost.example.com. У Bifrost нет публичного хоста. Должен быть HTTPS, если это не localhost, частная сеть или хост .local.

## Отчёт: бюджеты, лимиты скорости и расход по моделям для виртуального ключа.
## Имя ключа, имена бюджетов и пулов, имена провайдеров и моделей, а также ID
## бюджетов оставлены как их отправляет Bifrost.

# Лимит, заданный для одного провайдера; $name — имя провайдера или его
# номер в списке ключа.
usage-bifrost-provider-scope = Провайдер { $name }
# Лимит, заданный для одной модели; $name — имя модели, при наличии вместе с
# провайдером (openai · gpt-4o), или её номер.
usage-bifrost-model-scope = Модель { $name }
# Измерение лимита скорости.
usage-bifrost-tokens = Токены
usage-bifrost-requests = Запросы
# Лимит скорости из именованного пула: $source — имя пула, например Team pool,
# а $limit — что ограничивается (usage-bifrost-tokens или usage-bifrost-requests).
usage-bifrost-sourced-limit = { $source } { $limit }
# Лимит скорости для одного провайдера или модели: $scope — область выше,
# а $limit — имя лимита.
usage-bifrost-scoped-limit = { $scope } { $limit }
# Бюджет без собственного имени.
usage-bifrost-budget = Бюджет
# Бюджет для одного провайдера или модели: $scope — область выше, а $budget —
# имя бюджета.
usage-bifrost-scoped-budget = { $scope } · { $budget }
# Календарный период бюджета — как имя лимита после бюджета ($budget),
# в имени баланса и после суммы ($amount, например $42.17 / $125.00).
usage-bifrost-periodic = { $budget } · { $period ->
        [hourly] Час
        [daily] День
        [weekly] Неделя
        [monthly] Месяц
        [quarterly] Квартал
       *[yearly] Год
    }
usage-bifrost-period = { $period ->
        [hourly] Час
        [daily] День
        [weekly] Неделя
        [monthly] Месяц
        [quarterly] Квартал
       *[yearly] Год
    }
usage-bifrost-amount-period = { $amount } · { $period ->
        [hourly] Час
        [daily] День
        [weekly] Неделя
        [monthly] Месяц
        [quarterly] Квартал
       *[yearly] Год
    }
# Баланс бюджета без лимита: только то, что потрачено.
usage-bifrost-spend = Расход
# Бюджет без имени пула, по его ID ($id); $budget — имя бюджета.
usage-bifrost-budget-id = { $budget } { $id }
usage-bifrost-rate-limits = Лимиты скорости
# Лимит скорости, максимум которого Bifrost не сообщает.
usage-bifrost-unavailable = Недоступно
# Показывается, когда Bifrost отключил виртуальный ключ.
usage-bifrost-virtual-key = Виртуальный ключ
usage-bifrost-status = Статус
usage-bifrost-inactive = Неактивен
usage-bifrost-budgets = Бюджеты
usage-bifrost-models = Модели
# Строка модели без имени модели.
usage-bifrost-model = Модель
# Расход модели: $cost в долларах, например $5.00, и $tokens — сокращённое
# количество, например 1.2M.
usage-bifrost-model-cost = { $cost } · { $tokens } токенов
# Сколько ещё моделей имели расход, кроме перечисленных.
usage-bifrost-other-models = Другие модели
