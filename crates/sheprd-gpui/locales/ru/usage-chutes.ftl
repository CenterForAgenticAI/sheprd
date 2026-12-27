# Использование плана Chutes в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-chutes-setting-api-key = API-ключ Chutes (cpk_…), созданный по инструкции на https://chutes.ai/docs/getting-started/authentication.
usage-chutes-setting-base-url = Необязательно. HTTPS URL API управления. По умолчанию https://api.chutes.ai.

## Отчёт: скользящие и месячные квоты подписки или поквотные лимиты
## аккаунта по chute. Названия планов, квот и единиц измерения оставлены
## как их отправляет Chutes.

# Скользящая квота, которая пополняется за четыре часа.
usage-chutes-rolling = 4 часа
usage-chutes-monthly = Месяц
# Квота, которой Chutes не дал имени.
usage-chutes-quota = Квота
# Раздел со значениями каждой квоты.
usage-chutes-quota-title = Квота
# Использование квоты: $used из $limit, обычные числа вроде 250 и 1000,
# в $unit — собственной единице Chutes (например requests) или
# usage-chutes-credits.
usage-chutes-amounts = { $used }/{ $limit } { $unit }
# Единица измерения квоты, которой Chutes не дал имени.
usage-chutes-credits = кредиты
# Строка плана для аккаунта без подписки.
usage-chutes-no-subscription = Нет активной подписки
# Строка плана, когда Chutes вообще не сообщает квоты.
usage-chutes-no-usage = Нет данных об использовании
