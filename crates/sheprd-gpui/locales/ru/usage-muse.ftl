# Использование плана Muse Code в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-muse-setting-token = Access token device-code Muse CLI (начинается с dca:), используется, когда на этом хосте нет `muse login`. Это providers.meta.access_token в ~/.config/muse/auth.json на машине, где вы выполняли `muse login`. На Mac, где `muse login` сохранил его в связке ключей, укажите muse в show_providers и нажмите Allow в панели использования вместо настройки этого параметра. Ключи дашборда LLM_ и inference-ключи LLM| не принимаются.

## Отчёт: скользящие и недельные окна подписки или причина, по которой у
## входа их нет. Название плана оставлено как его отправляет Muse.

# Строка плана, когда вход не указывает план.
usage-muse-login = Вход Muse
usage-muse-subscription = Подписка
usage-muse-status = Статус
usage-muse-payment-required = Нужен способ оплаты; завершите настройку биллинга на https://dev.meta.ai
usage-muse-no-subscription = Для этого входа нет активной подписки
usage-muse-no-quota = Квота не включена в ответ этого входа
# Скользящее окно, отличное от 5 часов; $hours — его длина, например 2.
usage-muse-hours = { $hours ->
        [one] { $hours } час
       *[other] { $hours } ч
    }
