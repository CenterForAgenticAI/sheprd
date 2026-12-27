# Сбои подключения к хосту по SSH. «Мост» — SSH-соединение, которое
# переносит трафик приложения к Herdr на хосте.

error-client-ssh-cancelled = SSH-соединение отменено
error-client-ssh-closed = SSH-мост закрыт; проверьте доверие к хосту, аутентификацию и установку удалённого Herdr
error-client-ssh-invalid-socket = недопустимое имя сокета на хосте
error-client-ssh-invalid-target = недопустимая цель SSH (параметры, элементы управления и пароли запрещены)
error-client-ssh-known-hosts-unavailable = SSH не имеет пользовательского файла known_hosts для сохранения ключа хоста
error-client-ssh-output-limit = вывод запуска SSH превышает предел
# $error — причина, одно из сообщений error-client-ssh-failure.
error-client-ssh-refused = SSH-мост закрыт: { $error }
error-client-ssh-timeout = поиск SSH истёк по времени
error-client-ssh-unchecked = ключ SSH этого хоста не проверен
error-client-ssh-unsupported = проброс портов SSH не поддерживается на этой платформе

# Почему SSH закрыл мост, показывается после «SSH-мост закрыт:» или отдельно.
error-client-ssh-failure-auth = аутентификация не удалась; загрузите ключ в агент или откройте соединение ControlMaster в терминале
error-client-ssh-failure-herdr-missing = на хосте не установлен Herdr
error-client-ssh-failure-host-key = ключ хоста не доверен; проверьте его, запустив ssh к хосту в терминале
error-client-ssh-failure-local-network-denied = macOS запретил Sheprd доступ к локальной сети. Если он только что спросил, разрешите и повторите; иначе включите Sheprd в Системные настройки › Конфиденциальность и безопасность › Локальная сеть
error-client-ssh-failure-no-route = нет маршрута к хосту
error-client-ssh-failure-other = проверьте доверие к хосту, аутентификацию и установку удалённого Herdr
# Tailscale SSH отвечает на аутентификацию политикой тейлнета, а в режиме
# проверки хост удерживает соединение, пока пользователь не докажет личность
# в браузере. $url — адрес, который ssh должен открыть; он обслуживает только
# это соединение, поэтому повторное подключение терминала получает другой адрес.
# Адрес читается последним как итоговый шаг, а поверхность с местом для ссылки
# показывает её отдельной строкой, а не вырезает из этого предложения.
error-client-ssh-failure-tailscale = Tailscale SSH хочет подтвердить вашу личность: подключитесь к этому хосту из терминала и выполните проверку, которую он запросит
error-client-ssh-failure-tailscale-url = Tailscale SSH хочет подтвердить вашу личность: откройте { $url } для аутентификации, затем повторите
error-client-ssh-failure-unreachable = хост недоступен
error-client-ssh-failure-relay-banned = ретранслятор заблокировал сетевой адрес этого компьютера
# $reason — одно из сообщений error-client-ssh-ban-reason.
error-client-ssh-failure-relay-banned-for = ретранслятор заблокировал сетевой адрес этого компьютера за { $reason }
# $ban — одно из сообщений выше о блокировке; $minutes — целое число.
error-client-ssh-failure-relay-banned-lifts = { $ban }; блокировка снимется примерно через { $minutes } мин

# За что получен бан ретранслятора, показывается после «заблокировал … за».
error-client-ssh-ban-reason-bad-proof = неверные доказательства ключей
error-client-ssh-ban-reason-bandwidth = передача большего объёма данных, чем разрешает ретранслятор за час
error-client-ssh-ban-reason-connection-cap = слишком много одновременных соединений
error-client-ssh-ban-reason-limited = превышение лимитов ретранслятора
error-client-ssh-ban-reason-malformed = данные не по протоколу ретранслятора
error-client-ssh-ban-reason-manual = решение оператора ретранслятора
error-client-ssh-ban-reason-probe = соединения, удержанные открытыми без запроса
