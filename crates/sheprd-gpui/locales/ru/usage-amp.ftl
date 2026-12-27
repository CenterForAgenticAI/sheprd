# Использование плана Amp в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-amp-setting-api-key = Токен доступа Amp, созданный в настройках Amp на https://ampcode.com/settings. Не нужен, если Amp CLI установлен и авторизован на хосте (`amp login`).
usage-amp-setting-cookie = Сессия браузера ampcode.com, используется, когда недоступны ни CLI, ни токен; показывает только Amp Free. Войдите на https://ampcode.com, откройте Developer Tools → Application → Cookies → https://ampcode.com и скопируйте cookie `session` как "session=value".

## Отчёт: месячные лимиты подписки, кредиты и балансы рабочих пространств.
## Названия планов, включая Amp Free, и имена организаций оставлены как их
## отправляет Amp.

# Лимит: какая часть месячного лимита Orb использована.
usage-amp-orb-usage = Использование Orb
usage-amp-monthly-allowances = Месячные лимиты
# Оставшийся лимит агента в этом месяце; значение — сумма в долларах.
usage-amp-agent = Агент
# Оставшиеся машинные часы Orb в этом месяце для размера a1.small.
usage-amp-orb-hours = Orb (часы a1.small)
# $hours — целое число часов, например 732.
usage-amp-hours = { $hours } ч
usage-amp-under-an-hour = < 1 ч
usage-amp-individual-credits = Личные кредиты
# Баланс кредитов рабочего пространства; $name — имя рабочего пространства.
usage-amp-workspace = Рабочее пространство { $name }
usage-amp-account = Аккаунт
usage-amp-organization = Организация
