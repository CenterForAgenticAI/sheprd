# Использование плана Windsurf в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-windsurf-setting-session = Набор сессии windsurf.com для живой квоты. Войдите на https://windsurf.com/profile в Chrome, откройте Developer Tools → Application → Local Storage → https://windsurf.com (или https://app.devin.ai) и скопируйте значения devin_session_token, devin_auth1_token, devin_account_id и devin_primary_org_id в один JSON-объект: {"{"}"devin_session_token": "…", "devin_auth1_token": "…", "devin_account_id": "…", "devin_primary_org_id": "…"{"}"}. Без этого показывается план, который редактор Windsurf кэшировал при последнем запуске; на Mac, где запущен Sheprd, только если windsurf указан в show_providers, так как macOS может запросить подтверждение перед чтением данных другого приложения.

## Отчёт: счётчики сообщений и действий flow, отсутствие дневной и недельной
## квот и дата продления плана. Названия планов оставлены как их отправляет
## Windsurf.

usage-windsurf-messages = Сообщения
usage-windsurf-flow-actions = Действия flow
usage-windsurf-plan = План
# Когда план продлевается; значение — дата.
usage-windsurf-renews = Продление
