# Использование плана ZoomMate в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-zoommate-setting-cookie = Cookie сессии Zoom. Войдите на https://zoommate.zoom.us, откройте Developer Tools > Application > Cookies для https://zoommate.zoom.us (cookie входа Zoom, такие как _zm_ssid, _zm_lang и cf_clearance, живут на zoom.us) и вставьте их все как "name=value; name2=value2". При каждом обновлении они обмениваются на краткоживущий токен.
usage-zoommate-setting-token = Bearer-токен вместо cookie: на https://zoommate.zoom.us откройте Developer Tools > Network, перезагрузите страницу использования AI credit, выберите запрос credits/status и скопируйте его заголовок Authorization без "Bearer ". Он истекает примерно через час.

## Отчёт: кредиты за цикл, возможный перерасход и то, исчерпана ли квота.

usage-zoommate-credits = Кредиты
usage-zoommate-credits-used = Использовано кредитов
usage-zoommate-credits-left = Осталось кредитов
usage-zoommate-budget = Бюджет
usage-zoommate-unlimited = Безлимитно
usage-zoommate-overage = Перерасход
# Кредиты, потраченные сверх бюджета; $credits — число с двумя знаками после
# запятой, например 12.50.
usage-zoommate-overage-credits = { $credits } кредитов
usage-zoommate-quota = Квота
usage-zoommate-exhausted = Исчерпана
