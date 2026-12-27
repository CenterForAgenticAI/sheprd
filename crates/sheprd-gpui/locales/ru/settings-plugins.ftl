# Настройки > Плагины: значения, которые сообщают плагины хостов, переключатель
# для каждого значения и предпросмотр строк боковой панели, которые они создают.

settings-plugins-search-placeholder = Поиск значений плагинов...
settings-plugins-config-note = Показанное значение становится отдельной строкой в [ui.sidebar] вашего конфига Herdr, поэтому терминальное приложение тоже его покажет.
# Чего endpoint Herdr пока не умеет, чтобы страница не обещала лишнего.
settings-plugins-limits = Herdr пока не позволяет этому приложению перечислять, включать или отключать плагины и читать их логи; используйте `herdr plugin` на хосте. Отсюда ничего не устанавливается.
settings-plugins-no-window = Откройте окно сессии, чтобы увидеть, что сообщают ваши плагины. Настройки Sheprd остаются доступны.
settings-plugins-read-only = Настройки Herdr на этой платформе доступны только для чтения.
settings-plugins-unavailable = Настройки Herdr недоступны. Перезагрузите, чтобы попробовать снова.
settings-plugins-scope-agents = Агенты
settings-plugins-scope-spaces = Рабочие пространства
# $scope — «Агенты» или «Рабочие пространства», $sample — значение, сообщённое плагином,
# $hosts — хосты, которые его сообщают.
settings-plugins-detail = { $scope } · «{ $sample }» · { $hosts }
settings-plugins-detail-missing = { $scope } · не сообщается
settings-plugins-status-labels = Метки статуса
settings-plugins-status-labels-detail = { $count ->
        [one] Агенты · { $count } называет свой статус сам, например «{ $sample }»
        [few] Агенты · { $count } называют свой статус сами, например «{ $sample }»
       *[other] Агенты · { $count } называют свой статус сами, например «{ $sample }»
    }
settings-plugins-none = Ни один плагин или hook пока не сообщает пользовательские значения на подключённом хосте.
settings-plugins-no-match = Подходящих значений нет.
settings-plugins-native-rows = Это приложение рисует собственные строки боковой панели ([usage] inline = false), поэтому эти переключатели меняют только терминальное приложение.
settings-plugins-use-herdr-rows = Использовать строки боковой панели Herdr в этом приложении
settings-plugins-default-rows = Пока строки Herdr используются по умолчанию, боковая панель показывает собственные строки этого приложения. Показ значения переключит её на настроенные строки Herdr в вашем стиле строк; предпросмотр показывает, как они выглядят.
settings-plugins-preview = Предпросмотр
