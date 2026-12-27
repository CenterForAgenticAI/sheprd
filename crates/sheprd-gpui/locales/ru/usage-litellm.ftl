# Использование плана LiteLLM в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-litellm-setting-api-key = Виртуальный ключ LiteLLM (sk-…), выданный вашим прокси LiteLLM, например в его admin UI в разделе Virtual Keys. Master key не нужен.
usage-litellm-setting-base-url = URL прокси LiteLLM, с /v1 или без него, например https://litellm.example.com. Он должен использовать HTTPS, если это не localhost, не частная сеть и не хост .local.

## Отчёт: личный и командный бюджеты ключа или его расход за этот месяц,
## если прокси скрывает бюджеты. Псевдонимы команд ($team, например ai)
## оставлены как их называет прокси.

# Окно и баланс бюджета, по владельцу.
usage-litellm-personal-budget = Личный бюджет
usage-litellm-team-budget = Бюджет команды
usage-litellm-team-named-budget = Бюджет команды { $team }
# То же, для расхода без лимита бюджета.
usage-litellm-personal-spend = Личный расход
usage-litellm-team-spend = Расход команды
usage-litellm-team-named-spend = Расход команды { $team }
# Расход, суммированный из self-scoped отчёта о расходах, когда бюджет неизвестен.
usage-litellm-key-spend-only = Только расход ключа
usage-litellm-user-spend-only = Только расход пользователя
# Заголовок раздела: виртуальный ключ, его команда и срок действия.
usage-litellm-key = Ключ
usage-litellm-team = Команда
usage-litellm-key-expires = Срок действия ключа
# Строка плана: отчёт получен по виртуальному ключу.
usage-litellm-api-key = API-ключ
usage-litellm-spend-report = Отчёт о расходах
usage-litellm-period = Период
# $start и $end — первый и последний дни отчёта, например 2026-09-01.
usage-litellm-period-range = { $start } – { $end } UTC
