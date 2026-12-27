# Использование плана OpenAI в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-openai-setting-api-key = Admin API-ключ организации (sk-admin-...), созданный владельцем организации на https://platform.openai.com/settings/organization/admin-keys. Ключи проектов и service account не могут читать использование организации.
usage-openai-setting-project-id = Необязательно. ID проекта (proj_...) с https://platform.openai.com/settings/organization/projects, чтобы ограничить расход и использование этим проектом.
usage-openai-setting-history-days = Необязательно. За сколько дней суммировать расход, от 1 до 365. По умолчанию 30.
usage-openai-setting-balance-fallback = Необязательно. Установите 1, чтобы показывать устаревший баланс предоплаченных кредитов, если ключ не может читать использование организации (для старых пользовательских API-ключей). Игнорируется вместе с project_id.

## Отчёт: расход API организации и использование completions из Admin API
## или устаревший баланс credit grant. Позиции, модели и ID проектов
## оставлены как их отправляет OpenAI.

# Баланс расходов за $days дней из настройки history.
usage-openai-spend-days = { $days ->
        [1] Расход за сегодня
       *[other] Расход за последние { $days } дн.
    }
usage-openai-spend = Расход
usage-openai-today = Сегодня
usage-openai-last-7-days = Последние 7 дней
usage-openai-completions = Completions
usage-openai-requests = Запросы
usage-openai-input-tokens = Входные токены
usage-openai-cached-input-tokens = Кэшированные входные токены
usage-openai-output-tokens = Выходные токены
usage-openai-spend-by-line-item = Расход по позициям
# Расход, для которого Admin API не указал позицию.
usage-openai-unnamed-line-item = API
usage-openai-tokens-by-model = Токены по моделям
# Токены, для которых Admin API не указал модель.
usage-openai-unnamed-model = Responses и Chat Completions
# Строка плана: чтение по Admin API-ключу, для всех проектов или для
# $project — ID проекта, например proj_abc.
usage-openai-admin-api = Admin API
usage-openai-admin-api-project = Admin API: { $project }
# Строка плана для резервного варианта с устаревшим балансом.
usage-openai-api-balance = Баланс API
usage-openai-api-credits-left = Осталось кредитов API
usage-openai-used = Использовано
usage-openai-next-expiry = Следующее истечение
usage-openai-credit-grants = Кредитные гранты
