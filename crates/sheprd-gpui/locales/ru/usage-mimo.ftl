# Использование плана Xiaomi MiMo в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-mimo-setting-cookie = Сессия консоли MiMo. Войдите на https://platform.xiaomimimo.com/#/console/balance, откройте Developer Tools → Application → Cookies → https://platform.xiaomimimo.com, скопируйте cookie api-platform_serviceToken и userId (а также api-platform_ph и api-platform_slh, если они есть) и вставьте их как "api-platform_serviceToken=value; userId=value".
usage-mimo-setting-base-url = Необязательно. HTTPS URL API. По умолчанию https://platform.xiaomimimo.com/api/v1.

## Отчёт: баланс, какая его часть оплачена или выдана, и месячные кредиты
## токен-плана. Название плана оставлено как его отправляет MiMo.

usage-mimo-paid = Оплачено
usage-mimo-granted = Выдано
usage-mimo-token-plan = Токен-план
# $used и $limit — количества кредитов, например 10,100,158 и 200,000,000;
# $count — лимит числом, для формы множественного числа.
usage-mimo-credits-used = { $count ->
        [one] { $used } из { $limit } кредита
       *[other] { $used } из { $limit } кредитов
    }
# Состояние токен-плана после окончания его периода.
usage-mimo-expired = Истёк
usage-mimo-balance = Баланс
# Заголовок раздела: баланс аккаунта и токен-план.
usage-mimo-account = Аккаунт
