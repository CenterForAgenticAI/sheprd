# Раздел pull request во всплывающем меню рабочего пространства: карточка
# pull request для ветки или строка с причиной, почему его нет.

pr-menu-heading = Запрос на слияние
pr-menu-files = { $count ->
        [one] { $count } файл
        [few] { $count } файла
       *[other] { $count } файлов
    }
pr-menu-checking = Проверка GitHub...
# Показанный pull request получен из предыдущего ответа; $message объясняет,
# почему его не удалось обновить, на английском.
pr-menu-stale = Устарело: { $message }
pr-menu-none = Для этого origin и ветки PR не найден.
pr-menu-workspace-changed = Рабочее пространство изменилось или отключено. Откройте меню снова.
