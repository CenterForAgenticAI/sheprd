# Использование плана Droid в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-factory-setting-api-key = API-ключ Factory (fk-…) с https://app.factory.ai/settings/api-keys.
usage-factory-setting-cookie = Используется, когда API-ключ не задан. Войдите на https://app.factory.ai, откройте Developer Tools > Application > Cookies > https://app.factory.ai и скопируйте cookie сессии (wos-session, access-token и любые *.session-token) в формате "name=value; name2=value2".

## Отчёт: окна на 5 часов, неделю и месяц или старые лимиты токенов
## Standard и Premium, баланс дополнительного использования и организация.
## Имена тарифа, плана и организации оставлены как их отправляет Factory.

# Окна пула токенов Core, рядом со стандартными.
usage-factory-core-session = Core 5 часов
usage-factory-core-weekly = Core за неделю
usage-factory-core-monthly = Core за месяц
usage-factory-extra-usage = Баланс дополнительного использования
# Токенные лимиты старой системы биллинга.
usage-factory-standard = Standard
usage-factory-premium = Premium
# Строка плана с действием после превышения лимитов: $plan — тариф и план,
# например Factory Team - Pro; $preference — слово Factory для fallback,
# например credits.
usage-factory-plan-fallback = { $plan } — Fallback: { $preference }
# То же, но без тарифа или плана.
usage-factory-fallback = Fallback: { $preference }
usage-factory-organization = Организация
# Название организации.
usage-factory-name = Название
