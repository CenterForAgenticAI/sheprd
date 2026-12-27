# Использование плана Alibaba в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-alibaba-setting-cookie = Сессия консоли Model Studio. Войдите на страницу Coding Plan по адресу https://modelstudio.console.alibabacloud.com (или https://bailian.console.aliyun.com в Китае), откройте Developer Tools > Application > Cookies для этого сайта и скопируйте как минимум login_aliyunid_ticket, login_aliyunid_pk, login_aliyunid_csrf и cna. Вставьте их как "name=value; name2=value2" или скопируйте весь заголовок Cookie запроса data/api.json на вкладке Network.
usage-alibaba-setting-api-key = API-ключ Coding Plan (sk-sp-...) со страницы Coding Plan в консоли Model Studio. Используется, когда cookie консоли не работает; некоторые аккаунты в материковом Китае отвечают только на cookie.
usage-alibaba-setting-region = Необязательно. "intl" (modelstudio.console.alibabacloud.com) или "cn" (bailian.console.aliyun.com). Если не задано, сначала пробуется International, затем материковый Китай.
usage-alibaba-setting-sec-token = Необязательно. sec_token консоли, если его не удалось прочитать из /tool/user/info.json: в Developer Tools > Network это поле формы sec_token запроса data/api.json на странице Coding Plan.

## Отчёт: запросы Coding Plan, использованные в каждом окне квоты. Названия
## планов оставлены как их отправляет Alibaba.

usage-alibaba-requests-used = Использовано запросов
# Имя окна квоты рядом с использованными запросами из общего количества.
usage-alibaba-window = { $kind ->
        [session] Сессия
        [weekly] Неделя
       *[monthly] Месяц
    }
# Показывается для активного плана, квоту которого Alibaba не сообщает.
usage-alibaba-coding-plan = Coding Plan
usage-alibaba-status = Статус
usage-alibaba-active-unreported = Активен, квота не сообщается
