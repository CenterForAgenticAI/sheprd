# Использование плана Aixy в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-aixy-setting-api-key = API-ключ Aixy уровня проекта, который использует ваша нагрузка, со страницы API keys проекта на https://dash.aixy-gateway.com. Использование — это собственный трафик этого ключа со всех машин.
usage-aixy-setting-base-url = Необязательно. URL шлюза для self-hosted или выделенного Aixy, с /v1 или без него. По умолчанию https://api.aixy-gateway.com. Должен быть HTTPS, если это не localhost, частная сеть или хост .local.

## Отчёт: бюджеты, применяемые к ключу, и собственное использование ключа
## за последние семь дней. Имена ключей и проектов оставлены как их
## отправляет Aixy.

usage-aixy-key-title = Ключ Aixy
usage-aixy-key = Ключ
usage-aixy-project = Проект
# Проект, которому Aixy не дал ни имени, ни ID.
usage-aixy-unknown = Неизвестно
# Когда Aixy получил эти значения; значение — его метка времени.
usage-aixy-observed = Наблюдалось
usage-aixy-budgets = Применимые бюджеты
# Имя бюджета: кого он покрывает ($scope), как часто сбрасывается ($interval),
# общий он или личный ($sharing) и останавливает ли запросы или только наблюдает
# за ними ($enforcement).
usage-aixy-budget = { $scope ->
        [organization] Организация
        [project] Проект
        [team] Команда
        [user] Пользователь
       *[api_key] Ключ
    } · { $interval ->
        [daily] День
        [weekly] Неделя
        [monthly] Месяц
       *[lifetime] Всё время
    } · { $sharing ->
        [shared] Общий
       *[personal] Личный
    } · { $enforcement ->
        [hard] Жёсткий
       *[monitor] Мониторинг
    }
# Короткое имя бюджета как лимита, например «Проект, месяц»; $scope и
# $interval — как в usage-aixy-budget.
usage-aixy-budget-short = { $scope ->
        [organization] Организация
        [project] Проект
        [team] Команда
        [user] Пользователь
       *[api_key] Ключ
    } { $interval ->
        [daily] день
        [weekly] неделя
        [monthly] месяц
       *[lifetime] всё время
    }
# Состояние бюджета в долларах, например $70.00: осталось $left из $limit,
# потрачено $spent.
usage-aixy-budget-left = осталось { $left } из { $limit }, потрачено { $spent }
# То же для бюджета, который останавливает запросы; здесь также есть $reserved
# для запросов, которые ещё выполняются.
usage-aixy-budget-reserved = осталось { $left } из { $limit }, потрачено { $spent }, зарезервировано { $reserved }
usage-aixy-unavailable = Недоступно
# Баланс: сколько стоили последние семь дней ключа в той мере, в какой Aixy
# смог это атрибутировать.
usage-aixy-attributed-week = Последние 7 дней, атрибутировано
usage-aixy-week = Последние 7 дней · этот ключ
usage-aixy-requests = Запросы
usage-aixy-tokens = Токены
usage-aixy-attributed-spend = Атрибутированный расход
usage-aixy-cost-coverage = Покрытие стоимости
# Сколько запросов имеют стоимость: $attributed из всех $requests, из них
# $partial — лишь частично. Каждое значение — число с разделителями, например 1,200.
usage-aixy-coverage = { $attributed } / { $requests } запросов, { $partial } частично
