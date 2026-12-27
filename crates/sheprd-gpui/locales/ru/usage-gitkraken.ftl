# Использование плана GitKraken AI в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-gitkraken-setting-token = Access token сессии аккаунта GitKraken. Войдите на https://gitkraken.dev/account#ai-usage, откройте Developer Tools > Network, выберите успешный запрос ai-tasks/usage и скопируйте только значение после "Bearer " в его заголовке Authorization. Замените его, когда срок действия истечёт.
usage-gitkraken-setting-org-id = Необязательно. ID организации: заголовок gk-org-id того же запроса, чтобы читать общий пул этой организации.

## Отчёт: недельные личные кредиты и общий пул организации.
## $amount, $used и $limit — количества кредитов как есть, например 1,200 или
## 55.50; $count — число, по которому выбирается форма множественного числа.

usage-gitkraken-weekly-usage = Использование за неделю
usage-gitkraken-personal = Личные
# Кредиты организации, общие для её участников.
usage-gitkraken-shared-pool = Общий пул
usage-gitkraken-your-share = Ваше использование из общего пула
# Кредиты общего пула, использованные другими участниками.
usage-gitkraken-rest = Остальная часть организации
usage-gitkraken-credits = { $count ->
       [few] { $amount } кредита
       *[other] { $amount } кредитов
    }
# Использованные кредиты из недельного лимита; $count — размер лимита.
usage-gitkraken-used-of = { $count ->
       *[other] использовано { $used } / { $limit } кредитов
    }
# Использованные кредиты без лимита; $count — использованные кредиты.
usage-gitkraken-used-unlimited = { $count ->
       *[other] использовано { $used } кредитов · безлимитно
    }
# Использованные кредиты при полном отсутствии лимита; $count — как выше.
usage-gitkraken-used-no-allowance = { $count ->
       *[other] использовано { $used } кредитов · лимит не задан
    }
