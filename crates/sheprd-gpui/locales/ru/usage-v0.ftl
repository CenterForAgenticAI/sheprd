# Использование плана v0 в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-v0-setting-api-key = API-ключ v0 Platform с https://v0.app/settings/keys.
usage-v0-setting-scope = Необязательно. ID или slug проекта, чтобы читать биллинг и лимит скорости в этом scope.

## Отчёт: лимит биллинга, баланс on-demand и лимит скорости API. Тип
## биллинга (token или legacy) и scope проекта оставлены как их отправляет v0.

usage-v0-api = v0 API
usage-v0-rate-limit = Лимит скорости
usage-v0-billing-remaining = Остаток биллинга
usage-v0-on-demand-balance = Баланс on-demand
usage-v0-rate-limit-remaining = Остаток лимита скорости
usage-v0-billing-type = Тип биллинга
usage-v0-scope = Область
# Сколько осталось от лимита; $remaining и $limit — числа с разделителями,
# например 750 и 1,000.
usage-v0-remaining-of = { $remaining } из { $limit }
# Лимит, для которого v0 не сообщает оставшееся значение; $limit как выше.
usage-v0-unavailable = Недоступно (лимит { $limit })
