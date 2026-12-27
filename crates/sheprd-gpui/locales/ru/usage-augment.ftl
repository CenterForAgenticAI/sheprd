# Использование плана Augment в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-augment-setting-cookie = Сессия браузера app.augmentcode.com, используется, когда Auggie CLI не авторизован. Войдите на https://app.augmentcode.com, откройте Developer Tools → Application → Cookies → https://app.augmentcode.com и скопируйте cookie сессии (например `_session`, `session`, `web_rpc_proxy_session` или `auth0`), вставив их одним заголовком: "name=value; name2=value2".

## Отчёт: кредиты за расчётный цикл. Названия планов, такие как Max Plan,
## оставлены как их пишет Augment или auggie.

# Баланс: сколько кредитов осталось из лимита цикла.
usage-augment-credits-left = Осталось кредитов
# Строка плана, когда auggie не называет план: месячный лимит, где
# $amount — число с разделителями, например 450,000.
usage-augment-credits-per-month = { $amount } кредитов/мес.
