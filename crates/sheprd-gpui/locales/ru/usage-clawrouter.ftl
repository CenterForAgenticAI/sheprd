# Использование плана ClawRouter в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-clawrouter-setting-api-key = API-ключ политики ClawRouter, созданный на https://clawrouter.openclaw.ai/dashboard/access.
usage-clawrouter-setting-base-url = Необязательно. HTTPS root сервиса или URL /v1 другого развёртывания ClawRouter. По умолчанию https://clawrouter.openclaw.ai.

## Отчёт: запросы, токены и стоимость роутера за этот месяц, его бюджет
## и каждый маршрутизированный провайдер. Имена провайдеров и имя журнала
## бюджета оставлены как их отправляет ClawRouter.

# Строка аккаунта: скольким провайдерам роутер отправлял запросы.
usage-clawrouter-routed-count = { $count } маршрутизированных провайдеров
# Строка плана: с месячным бюджетом или без него.
usage-clawrouter-managed-budget = Управляемый месячный бюджет
usage-clawrouter-unmetered = Без лимита
usage-clawrouter-requests = Запросы
# Все $requests, затем сколько $succeeded и $failed; каждое — число с разделителями,
# например 1,200.
usage-clawrouter-request-counts = { $requests } · успешно: { $succeeded } · ошибок: { $failed }
usage-clawrouter-tokens = Токены
# Все $tokens, затем сколько было $input и $output; каждое — число с разделителями.
usage-clawrouter-token-counts = { $tokens } · вход: { $input } · выход: { $output }
usage-clawrouter-actual-cost = Фактическая стоимость
usage-clawrouter-budget-ledger = Журнал бюджета
usage-clawrouter-monthly-budget = Месячный бюджет
# $amount потрачено из бюджета, например $0.012000 / $25.00; $remaining —
# оставшиеся доллары.
usage-clawrouter-budget-remaining = { $amount } · осталось { $remaining }
# Баланс: долларов потрачено в этом месяце.
usage-clawrouter-spent-this-month = Потрачено в этом месяце
usage-clawrouter-routed-providers = Маршрутизированные провайдеры
# Месяц провайдера: $requests и $tokens — числа с разделителями, $cost —
# доллары, например $0.004000.
usage-clawrouter-provider-usage = { $requests } запросов · { $cost } · { $tokens } токенов
usage-clawrouter-provider-cost = Стоимость провайдера
# Провайдер, которому ClawRouter не дал имени.
usage-clawrouter-unknown = Неизвестно
