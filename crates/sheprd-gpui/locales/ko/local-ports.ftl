# 활동 막대의 포트 섹션: 이 컴퓨터 사용자의 프로세스가 기다리는 TCP 포트와, 그 프로세스를 열기, 일시 정지, 재개, 멈추기 버튼입니다.

local-ports-title = 포트
local-ports-summary = 개발 { $dev }개 · 전체 { $total }개
local-ports-search = 포트, 프로세스, 워크스페이스 필터…
local-ports-search-clear = 검색 지우기
local-ports-no-match = 이 필터에 맞는, 연결을 기다리는 포트가 없습니다.
local-ports-refresh = 새로 고침
# 포트 표 위의 범위 필터 탭입니다.
local-ports-scope-smart = 스마트 보기
local-ports-scope-dev = 개발 및 서비스
local-ports-scope-exposed = 노출됨 (LAN *)
local-ports-scope-apps = 데스크톱 앱
local-ports-scope-system = 시스템
local-ports-sort-port = 포트
local-ports-sort-cpu = CPU
local-ports-sort-memory = 메모리
# 표의 열 제목입니다.
local-ports-column-process = 프로세스
local-ports-column-context = 워크스페이스 / 경로
local-ports-column-uptime = 실행 시간
local-ports-column-actions = 동작
# 스마트 보기에서 접을 수 있는 묶음 제목입니다.
local-ports-group-apps = 데스크톱 및 백그라운드 앱
local-ports-group-apps-hint = 배지 개수에서 제외
local-ports-collapsed-hint = 기본으로 접힘
local-ports-system = 시스템
local-ports-unsupported = 이 컴퓨터의 포트를 나열하고 신호를 보내려면 macOS나 Linux가 필요합니다.
local-ports-reading = 이 컴퓨터의 포트를 읽는 중…
local-ports-empty = 이 컴퓨터에서 연결을 기다리는 프로그램이 없습니다.
local-ports-failed = 포트를 읽지 못했습니다: { $error }
local-ports-paused = 일시 정지됨
local-ports-lan = LAN
local-ports-workspace = Herdr: { $workspace }
# 워크스페이스도, 루트가 아닌 디렉터리도 없는 프로세스에 붙이는 분류 이름입니다.
local-ports-kind-dev = 로컬 서비스
local-ports-kind-app = 데스크톱 앱
local-ports-kind-system = 시스템 데몬
local-ports-uptime-minutes = { $minutes }분
local-ports-uptime-hours = { $hours }시간 { $minutes }분
local-ports-uptime-days = { $days }일 { $hours }시간
local-ports-open = 열기
local-ports-pause = 일시 정지
local-ports-resume = 재개
local-ports-stop = 멈추기
local-ports-copy = 복사
local-ports-copy-url = URL 복사
local-ports-copied = 클립보드에 복사했습니다
# 고른 프로세스를 보여 주는 오른쪽 세부 정보 패인입니다.
local-ports-inspector-close = 세부 정보 닫기
local-ports-exposed-detail = LAN에 노출됨 ({ $address })
local-ports-local-only = 이 컴퓨터에서만
local-ports-details = 프로세스 세부 정보
local-ports-field-bind = 바인드 주소
local-ports-field-pid = PID
local-ports-field-process = 프로세스
local-ports-field-category = 분류
local-ports-field-directory = 디렉터리
local-ports-command = 명령줄
local-ports-report-stop = 프로세스 { $count }개를 멈췄습니다.
local-ports-report-pause = 프로세스 { $count }개를 일시 정지했습니다.
local-ports-report-resume = 프로세스 { $count }개를 재개했습니다.
local-ports-report-killed = { $count }개는 종료 요청을 무시해서 강제로 끝냈습니다.
local-ports-report-gone = { $count }개는 이미 끝나 있었습니다.
local-ports-report-failed = { $count }개에는 신호를 보내지 못했습니다.
local-ports-confirm-stop-title = 프로세스 { $count }개를 멈출까요?
local-ports-confirm-pause-title = 프로세스 { $count }개를 일시 정지할까요?
local-ports-confirm-stop-note = 각 프로세스에 종료를 요청하고, 몇 초 뒤에도 실행 중이면 강제로 끝냅니다. 저장하지 않은 작업은 사라질 수 있습니다.
local-ports-confirm-pause-note = 각 프로세스는 포트를 그대로 두지만, 재개할 때까지 응답하지 않습니다.
local-ports-confirm-row = { $address }의 { $process } (pid { $pid })
local-ports-confirm-cancel = 취소
local-ports-confirm-stop = 멈추기
local-ports-confirm-pause = 일시 정지
