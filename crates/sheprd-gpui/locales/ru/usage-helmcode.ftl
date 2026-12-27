# Использование плана Helmcode в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-helmcode-setting-cookie = Сессия дашборда. Войдите на https://cloud.helmcode.com/dashboard (или https://cloud.nan.builders/dashboard для NaN Builders), откройте Developer Tools > Network, перезагрузите страницу и скопируйте заголовок запроса Cookie у запроса к cloud-api.helmcode.com (или cloud-api.nan.builders). Developer Tools > Application > Cookies показывает те же cookie. Вставьте их как "name=value; name2=value2".
usage-helmcode-setting-tenant = К какому дашборду относится вставленная cookie: "helmcode" (по умолчанию) или "nanBuilders".

## Отчёт: токенная квота каждой модели и предоплаченный баланс. Имена
## моделей и tenant, такие как Helmcode Cloud, оставлены как их называет
## Helmcode.

usage-helmcode-model-quotas = Квоты моделей
usage-helmcode-prepaid-balance = Предоплаченный баланс
# Использованные токены модели из её лимита: $used и $cap — количества токенов
# как есть, например 250,000 и 1,000,000; $count — лимит, для формы множественного числа.
usage-helmcode-tokens = { $count ->
       [few] { $used } / { $cap } токена
       *[other] { $used } / { $cap } токенов
    }
# То же, с токенами, оплаченными из предоплаченного кредита ($credit, например 5,000).
usage-helmcode-tokens-credit = { $count ->
       [few] { $used } / { $cap } токена · из кредита { $credit }
       *[other] { $used } / { $cap } токенов · из кредита { $credit }
    }
