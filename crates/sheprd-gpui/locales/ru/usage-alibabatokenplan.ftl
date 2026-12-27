# Использование плана Alibaba Token Plan в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-alibabatokenplan-setting-region = Какой Token Plan читать: "intl" (International Team, по умолчанию), "cn" (China mainland Team), "intl-personal" или "cn-personal" (Personal/Solo).
usage-alibabatokenplan-setting-cookie = Нужно только без авторизованного Bailian CLI (bl). Войдите на страницу Token Plan (https://modelstudio.console.alibabacloud.com или https://bailian.console.aliyun.com в Китае), откройте Developer Tools > Application > Cookies для этого сайта и скопируйте как минимум login_aliyunid_ticket, login_aliyunid_pk, login_aliyunid_csrf и cna. Вставьте их как "name=value; name2=value2" или скопируйте весь заголовок Cookie запроса data/api.json на вкладке Network.
usage-alibabatokenplan-setting-sec-token = Необязательно. sec_token консоли, если его не удалось прочитать из /tool/user/info.json: в Developer Tools > Network это поле формы sec_token любого запроса data/api.json на странице Token Plan.

## Отчёт: кредиты плана токенов для командной подписки или окон личного
## плана. Отчёт Qwen Cloud тоже использует эти формулировки. Названия планов
## оставлены как их отправляет Alibaba.

# Баланс: сколько кредитов осталось из общего количества подписки.
usage-alibabatokenplan-credits-left = Осталось кредитов
# Показывается для командного аккаунта без активного token plan.
usage-alibabatokenplan-subscription = Подписка
usage-alibabatokenplan-active-plans = Активные token plan
usage-alibabatokenplan-none = Нет
usage-alibabatokenplan-credits-used = Использовано кредитов
# Имя окна рядом с использованными кредитами.
usage-alibabatokenplan-window = { $kind ->
        [session] Сессия
        [weekly] Неделя
       *[monthly] Месяц
    }
# Кредиты, использованные в окне: $used из $total, каждое — число с разделителями,
# например 5,000.
usage-alibabatokenplan-credits-of = { $used } / { $total } кредитов
