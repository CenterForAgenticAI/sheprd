# Использование плана Kimi Code в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-kimi-setting-api-key = API-ключ Kimi Code из консоли Kimi Code (https://www.kimi.com/code/console или https://www.kimi.ai/code/console для International). Не нужен, если Kimi Code CLI уже вошёл в аккаунт на хосте.
usage-kimi-setting-region = К какому сервису Kimi относятся учётные данные: "china" (по умолчанию, kimi.com) или "international" (kimi.ai). Ключи Moonshot Open Platform относятся к провайдеру moonshot.
usage-kimi-setting-base-url = HTTPS-база API Kimi Code для использования с API-ключом вместо https://api.kimi.com, для совместимого прокси. Если её задать, вход Kimi Code CLI использоваться не будет.
usage-kimi-setting-token = Ваша веб-сессия Kimi — для пула подписки и плана или отдельно. Войдите на https://www.kimi.com/code/console, откройте Developer Tools → Application → Cookies → https://www.kimi.com и скопируйте значение cookie `kimi-auth` (JWT, начинающийся с eyJ), без имени. На kimi.ai вместо этого скопируйте `access_token` из Local Storage. Не нужно, если Kimi указан в show_providers и вы вошли в Chrome или Safari.
usage-kimi-setting-cookie = Вместо token — целиком заголовок Cookie Kimi, содержащий kimi-auth, в формате "kimi-auth=value; …".

## Отчёт: 5-часовой лимит скорости, недельная квота запросов и месячный
## пул подписки. Названия планов, такие как Moderato, оставлены как их
## называет Kimi.

# Месячный пул, общий для всей подписки.
usage-kimi-total-usage = Общее использование
# 7-дневный лимит только для Kimi Code.
usage-kimi-code-weekly = Code за 7 дней
usage-kimi-requests = Запросы
usage-kimi-weekly-requests = Запросы за неделю
usage-kimi-rate-limit-requests = Запросы по лимиту скорости
# $used и $limit — количества запросов как есть, например 214 и 2,048.
usage-kimi-of = { $used } из { $limit }
