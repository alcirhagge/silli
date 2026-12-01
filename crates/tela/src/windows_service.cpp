// The service in session 0 supervises a headless, signed-in-session agent. It never
// creates a privileged interactive window. The ordinary UI uses a local admin-only pipe.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <sddl.h>
#include <aclapi.h>
#include <shlobj.h>
#include <wtsapi32.h>
#include <userenv.h>
#include <string>
#include <vector>
#include <algorithm>
#include <cstring>

namespace {
constexpr wchar_t service_name[] = L"SilliHost";
HANDLE service_stop = nullptr;
SERVICE_STATUS_HANDLE status_handle = nullptr;
SERVICE_STATUS service_status{};
DWORD session_id() { DWORD id = 0; ProcessIdToSessionId(GetCurrentProcessId(), &id); return id; }
std::wstring stop_name(DWORD id) { return L"Global\\Silli.Agent.Stop." + std::to_wstring(id); }
std::wstring sas_name(DWORD id) { return L"Global\\Silli.Agent.SAS." + std::to_wstring(id); }
std::wstring pipe_name() { return L"\\\\.\\pipe\\Silli.Agent.v1." + std::to_wstring(session_id()); }
struct Handle {
    HANDLE h = nullptr;
    explicit Handle(HANDLE value = nullptr) : h(value) {}
    ~Handle() { if (h && h != INVALID_HANDLE_VALUE) CloseHandle(h); }
    Handle(const Handle&) = delete; Handle& operator=(const Handle&) = delete;
};
struct Security {
    PSECURITY_DESCRIPTOR sd = nullptr;
    SECURITY_ATTRIBUTES sa{sizeof(SECURITY_ATTRIBUTES), nullptr, FALSE};
    Security() {
        // Protected ACL: only LocalSystem and elevated Administrators, including children.
        if (ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"O:BAG:BAD:P(A;OICI;GA;;;SY)(A;OICI;GA;;;BA)", SDDL_REVISION_1, &sd, nullptr)) sa.lpSecurityDescriptor = sd;
    }
    ~Security() { if (sd) LocalFree(sd); }
};
std::wstring folder(REFKNOWNFOLDERID id) {
    PWSTR value = nullptr;
    if (FAILED(SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, nullptr, &value))) return {};
    std::wstring result(value); CoTaskMemFree(value); return result;
}
std::wstring data_dir() { return folder(FOLDERID_ProgramData) + L"\\Silli"; }
DWORD protect(const std::wstring& path, Security& sec) {
    if (GetFileAttributesW(path.c_str()) & FILE_ATTRIBUTE_REPARSE_POINT) return ERROR_REPARSE_TAG_INVALID;
    BOOL present = FALSE, def = FALSE; PACL acl = nullptr; PSID owner = nullptr;
    GetSecurityDescriptorDacl(sec.sd, &present, &acl, &def);
    GetSecurityDescriptorOwner(sec.sd, &owner, &def);
    return SetNamedSecurityInfoW(const_cast<LPWSTR>(path.c_str()), SE_FILE_OBJECT,
        OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
        owner, nullptr, acl, nullptr);
}
bool trusted_directory(const std::wstring& path) {
    // Do not adopt a directory an unelevated user could have populated beforehand.
    // Otherwise an attacker-controlled config could become the service's password.
    PSECURITY_DESCRIPTOR sd=nullptr;PSID owner=nullptr;PACL acl=nullptr;
    DWORD e=GetNamedSecurityInfoW(path.c_str(),SE_FILE_OBJECT,OWNER_SECURITY_INFORMATION|DACL_SECURITY_INFORMATION,&owner,nullptr,&acl,nullptr,&sd);
    if(e)return false;
    bool trusted=owner&&(IsWellKnownSid(owner,WinBuiltinAdministratorsSid)||IsWellKnownSid(owner,WinLocalSystemSid))&&acl;
    if(trusted)for(DWORD i=0;i<acl->AceCount;++i){
        void* raw=nullptr;if(!GetAce(acl,i,&raw)){trusted=false;break;}
        auto header=static_cast<ACE_HEADER*>(raw);
        if(header->AceType==ACCESS_ALLOWED_ACE_TYPE){
            auto ace=static_cast<ACCESS_ALLOWED_ACE*>(raw);PSID sid=&ace->SidStart;
            if(!IsWellKnownSid(sid,WinBuiltinAdministratorsSid)&&!IsWellKnownSid(sid,WinLocalSystemSid)){trusted=false;break;}
        }else if(header->AceType!=ACCESS_DENIED_ACE_TYPE){trusted=false;break;}
    }
    if(sd)LocalFree(sd);return trusted;
}
void report(DWORD state) {
    service_status.dwServiceType = SERVICE_WIN32_OWN_PROCESS;
    service_status.dwCurrentState = state;
    service_status.dwControlsAccepted = state == SERVICE_RUNNING ? SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN | SERVICE_ACCEPT_SESSIONCHANGE : 0;
    service_status.dwWin32ExitCode = NO_ERROR;
    service_status.dwWaitHint = state == SERVICE_STOP_PENDING ? 8000 : 0;
    SetServiceStatus(status_handle, &service_status);
}
DWORD WINAPI control(DWORD code, DWORD, LPVOID, LPVOID) {
    if (code == SERVICE_CONTROL_STOP || code == SERVICE_CONTROL_SHUTDOWN) { report(SERVICE_STOP_PENDING); SetEvent(service_stop); }
    return NO_ERROR;
}
void enable_privilege(const wchar_t* name) {
    HANDLE token = nullptr;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &token)) return;
    Handle guard(token); TOKEN_PRIVILEGES p{}; p.PrivilegeCount = 1;
    if (LookupPrivilegeValueW(nullptr, name, &p.Privileges[0].Luid)) {
        p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        AdjustTokenPrivileges(token, FALSE, &p, 0, nullptr, nullptr);
    }
}
void service_log(const std::wstring& message) {
    std::wstring path = data_dir() + L"\\service.log";
    Handle file(CreateFileW(path.c_str(), FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr));
    if (file.h == INVALID_HANDLE_VALUE) return;
    SYSTEMTIME t{}; GetSystemTime(&t);
    wchar_t line[1200]; _snwprintf_s(line, _TRUNCATE, L"%04u-%02u-%02u %02u:%02u:%02u UTC %s\r\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, message.c_str());
    int n = WideCharToMultiByte(CP_UTF8, 0, line, -1, nullptr, 0, nullptr, nullptr);
    std::vector<char> utf8(n); WideCharToMultiByte(CP_UTF8, 0, line, -1, utf8.data(), n, nullptr, nullptr);
    DWORD wrote = 0; WriteFile(file.h, utf8.data(), n - 1, &wrote, nullptr);
}
bool start_agent(DWORD session, PROCESS_INFORMATION& process, HANDLE& stop, HANDLE job) {
    Security sec; if (!sec.sd) return false;
    stop = CreateEventW(&sec.sa, TRUE, FALSE, stop_name(session).c_str());
    if (!stop) return false;
    ResetEvent(stop);
    HANDLE token_raw = nullptr, primary_raw = nullptr;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_SESSIONID, &token_raw)) return false;
    Handle token(token_raw);
    if (!DuplicateTokenEx(token.h, MAXIMUM_ALLOWED, nullptr, SecurityImpersonation, TokenPrimary, &primary_raw)) return false;
    Handle primary(primary_raw);
    if (!SetTokenInformation(primary.h, TokenSessionId, &session, sizeof(session))) return false;
    wchar_t exe[32768]; if (!GetModuleFileNameW(nullptr, exe, 32768)) return false;
    std::wstring command = L"\"" + std::wstring(exe) + L"\" agente-sistema";
    std::wstring directory = std::wstring(exe).substr(0, std::wstring(exe).find_last_of(L'\\'));
    STARTUPINFOW startup{}; startup.cb = sizeof(startup); startup.lpDesktop = const_cast<LPWSTR>(L"winsta0\\default");
    startup.dwFlags = STARTF_USESHOWWINDOW; startup.wShowWindow = SW_HIDE;
    void* environment = nullptr; CreateEnvironmentBlock(&environment, primary.h, FALSE);
    BOOL ok = CreateProcessAsUserW(primary.h, exe, command.data(), nullptr, nullptr, FALSE,
        CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW | CREATE_SUSPENDED, environment, directory.c_str(), &startup, &process);
    if (environment) DestroyEnvironmentBlock(environment);
    if (!ok) return false;
    if (!AssignProcessToJobObject(job, process.hProcess)) {
        TerminateProcess(process.hProcess, ERROR_ACCESS_DENIED); CloseHandle(process.hThread); CloseHandle(process.hProcess); process = {}; return false;
    }
    ResumeThread(process.hThread); CloseHandle(process.hThread); process.hThread = nullptr;
    service_log(L"agent started in console session " + std::to_wstring(session) + L", PID " + std::to_wstring(process.dwProcessId));
    return true;
}
void WINAPI service_main(DWORD, LPWSTR*) {
    status_handle = RegisterServiceCtrlHandlerExW(service_name, control, nullptr); if (!status_handle) return;
    Handle stop(CreateEventW(nullptr, TRUE, FALSE, nullptr)); service_stop = stop.h;
    if (!service_stop) { report(SERVICE_STOPPED); return; }
    report(SERVICE_START_PENDING);
    enable_privilege(SE_TCB_NAME); enable_privilege(SE_ASSIGNPRIMARYTOKEN_NAME); enable_privilege(SE_INCREASE_QUOTA_NAME);
    Handle job(CreateJobObjectW(nullptr, nullptr));
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits{}; limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if (!job.h || !SetInformationJobObject(job.h, JobObjectExtendedLimitInformation, &limits, sizeof(limits))) { report(SERVICE_STOPPED); return; }
    PROCESS_INFORMATION process{}; HANDLE agent_stop = nullptr; HANDLE sas = nullptr; DWORD active = 0xFFFFFFFF;
    ULONGLONG retry = 0; report(SERVICE_RUNNING);
    while (WaitForSingleObject(service_stop, 300) == WAIT_TIMEOUT) {
        DWORD target = WTSGetActiveConsoleSessionId();
        bool ended = process.hProcess && WaitForSingleObject(process.hProcess, 0) != WAIT_TIMEOUT;
        if (process.hProcess && (target != active || ended)) {
            SetEvent(agent_stop);
            if (WaitForSingleObject(process.hProcess, 6000) == WAIT_TIMEOUT) TerminateProcess(process.hProcess, 0);
            CloseHandle(process.hProcess); process = {}; CloseHandle(agent_stop); agent_stop = nullptr;
            if(sas){CloseHandle(sas);sas=nullptr;}
            retry = GetTickCount64() + 1000;
        }
        if (!process.hProcess && target != 0xFFFFFFFF && target != 0 && GetTickCount64() >= retry) {
            active = target;
            if (!start_agent(active, process, agent_stop, job.h)) {
                service_log(L"agent start failed: " + std::to_wstring(GetLastError()));
                if (agent_stop) CloseHandle(agent_stop); agent_stop = nullptr;
                retry = GetTickCount64() + 3000;
            } else {Security sec;sas=CreateEventW(&sec.sa,FALSE,FALSE,sas_name(active).c_str());}
        }
        if(sas && process.hProcess && WaitForSingleObject(sas,0)==WAIT_OBJECT_0){
            HMODULE lib=LoadLibraryExW(L"sas.dll",nullptr,LOAD_LIBRARY_SEARCH_SYSTEM32);
            auto send=lib?reinterpret_cast<void(WINAPI*)(BOOL)>(GetProcAddress(lib,"SendSAS")):nullptr;
            HANDLE token=nullptr;
            if(send&&OpenProcessToken(process.hProcess,TOKEN_QUERY|TOKEN_DUPLICATE|TOKEN_IMPERSONATE,&token)){
                if(ImpersonateLoggedOnUser(token)){send(FALSE);RevertToSelf();}CloseHandle(token);
            }
            if(lib)FreeLibrary(lib);
        }
    }
    if (process.hProcess) {
        SetEvent(agent_stop);
        if (WaitForSingleObject(process.hProcess, 6000) == WAIT_TIMEOUT) TerminateProcess(process.hProcess, 0);
        CloseHandle(process.hProcess); CloseHandle(agent_stop);if(sas)CloseHandle(sas);
    }
    service_log(L"service stopped"); report(SERVICE_STOPPED); service_stop = nullptr;
}
bool transfer(HANDLE pipe, bool write, void* data, DWORD size, DWORD& bytes, DWORD timeout) {
    Handle event(CreateEventW(nullptr, TRUE, FALSE, nullptr)); OVERLAPPED ov{}; ov.hEvent = event.h;
    BOOL ok = write ? WriteFile(pipe, data, size, &bytes, &ov) : ReadFile(pipe, data, size, &bytes, &ov);
    if (ok) return true;
    if (GetLastError() != ERROR_IO_PENDING) return false;
    if (WaitForSingleObject(event.h, timeout) != WAIT_OBJECT_0) { CancelIoEx(pipe, &ov); GetOverlappedResult(pipe, &ov, &bytes, TRUE); return false; }
    return GetOverlappedResult(pipe, &ov, &bytes, FALSE) != FALSE;
}
}

extern "C" {
unsigned long silli_service_run() {
    SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    SERVICE_TABLE_ENTRYW entries[] = {{const_cast<LPWSTR>(service_name), service_main}, {nullptr, nullptr}};
    return StartServiceCtrlDispatcherW(entries) ? 0 : GetLastError();
}
int silli_is_system() {
    HANDLE token_raw = nullptr; if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token_raw)) return 0;
    Handle token(token_raw); BYTE buf[512]; DWORD used = 0;
    if (!GetTokenInformation(token.h, TokenUser, buf, sizeof(buf), &used)) return 0;
    return IsWellKnownSid(reinterpret_cast<TOKEN_USER*>(buf)->User.Sid, WinLocalSystemSid);
}
unsigned long silli_service_present() {
    SC_HANDLE scm = OpenSCManagerW(nullptr, nullptr, SC_MANAGER_CONNECT); if (!scm) return 0;
    SC_HANDLE service = OpenServiceW(scm, service_name, SERVICE_QUERY_STATUS); CloseServiceHandle(scm);
    if (!service) return 0; CloseServiceHandle(service); return 1;
}
unsigned long silli_data_path(wchar_t* dest, unsigned long cap) {
    auto path = data_dir(); if (path.size() + 1 > cap) return ERROR_INSUFFICIENT_BUFFER;
    std::copy(path.begin(), path.end(), dest); dest[path.size()] = 0; return 0;
}
unsigned long silli_prepare_data() {
    Security sec; if (!sec.sd) return GetLastError();
    auto path = data_dir();
    if (!CreateDirectoryW(path.c_str(), &sec.sa)) {
        if(GetLastError()!=ERROR_ALREADY_EXISTS)return GetLastError();
        if(!trusted_directory(path))return ERROR_ACCESS_DENIED;
    }
    DWORD e = protect(path, sec); if (e) return e;
    auto cfg = path + L"\\config.txt";
    if (GetFileAttributesW(cfg.c_str()) != INVALID_FILE_ATTRIBUTES) return protect(cfg, sec);
    return 0;
}
unsigned long silli_service_install() {
    wchar_t exe[32768]; if (!GetModuleFileNameW(nullptr, exe, 32768)) return GetLastError();
    auto expected = folder(FOLDERID_ProgramFiles) + L"\\Silli\\silli.exe";
    if (_wcsicmp(exe, expected.c_str()) != 0) return ERROR_BAD_PATHNAME;
    SC_HANDLE scm = OpenSCManagerW(nullptr, nullptr, SC_MANAGER_CREATE_SERVICE); if (!scm) return GetLastError();
    auto command = L"\"" + std::wstring(exe) + L"\" servico";
    SC_HANDLE service = OpenServiceW(scm, service_name, SERVICE_ALL_ACCESS);
    if (service) {
        if (!ChangeServiceConfigW(service, SERVICE_WIN32_OWN_PROCESS, SERVICE_AUTO_START, SERVICE_ERROR_NORMAL,
            command.c_str(), nullptr, nullptr, nullptr, L"LocalSystem", nullptr, L"Silli - anfitrião")) { DWORD e=GetLastError(); CloseServiceHandle(service); CloseServiceHandle(scm); return e; }
    } else service = CreateServiceW(scm, service_name, L"Silli - anfitrião", SERVICE_ALL_ACCESS,
        SERVICE_WIN32_OWN_PROCESS, SERVICE_AUTO_START, SERVICE_ERROR_NORMAL, command.c_str(), nullptr, nullptr, nullptr, nullptr, nullptr);
    DWORD e = service ? 0 : GetLastError(); CloseServiceHandle(scm); if (!service) return e;
    SERVICE_DESCRIPTIONW desc{const_cast<LPWSTR>(L"Silli: acesso remoto autenticado, inclusive bloqueio e UAC. A janela do usuário controla os acessos.")};
    ChangeServiceConfig2W(service, SERVICE_CONFIG_DESCRIPTION, &desc);
    SC_ACTION actions[] = {{SC_ACTION_RESTART, 3000}, {SC_ACTION_RESTART, 10000}, {SC_ACTION_NONE, 0}};
    SERVICE_FAILURE_ACTIONSW failure{86400, nullptr, nullptr, 3, actions}; ChangeServiceConfig2W(service, SERVICE_CONFIG_FAILURE_ACTIONS, &failure);
    if (!StartServiceW(service, 0, nullptr) && GetLastError() != ERROR_SERVICE_ALREADY_RUNNING) e = GetLastError();
    CloseServiceHandle(service); return e;
}
unsigned long silli_service_remove(int remove) {
    SC_HANDLE scm = OpenSCManagerW(nullptr, nullptr, SC_MANAGER_CONNECT); if (!scm) return GetLastError();
    SC_HANDLE service = OpenServiceW(scm, service_name, SERVICE_STOP | SERVICE_QUERY_STATUS | DELETE); DWORD e = service ? 0 : GetLastError(); CloseServiceHandle(scm);
    if (!service) return e == ERROR_SERVICE_DOES_NOT_EXIST ? 0 : e;
    SERVICE_STATUS st{}; ControlService(service, SERVICE_CONTROL_STOP, &st);
    ULONGLONG limit = GetTickCount64() + 12000;
    do { QueryServiceStatus(service, &st); if (st.dwCurrentState == SERVICE_STOPPED) break; Sleep(100); } while (GetTickCount64() < limit);
    if (st.dwCurrentState != SERVICE_STOPPED) e = ERROR_TIMEOUT;
    else if (remove && !DeleteService(service)) e = GetLastError();
    CloseServiceHandle(service); return e;
}
unsigned long silli_service_start_existing() {
    SC_HANDLE scm = OpenSCManagerW(nullptr, nullptr, SC_MANAGER_CONNECT); if (!scm) return GetLastError();
    SC_HANDLE service = OpenServiceW(scm, service_name, SERVICE_START); DWORD e = service ? 0 : GetLastError(); CloseServiceHandle(scm);
    if (!service) return e;
    if (!StartServiceW(service, 0, nullptr) && GetLastError() != ERROR_SERVICE_ALREADY_RUNNING) e=GetLastError();
    CloseServiceHandle(service); return e;
}
// Called in the headless agent, not the session-0 service. Keep each capture/input
// worker on the current input desktop; do not change lock/UAC settings.
int silli_follow_desktop() {
    struct Desktop {
        HDESK owned = nullptr;
        HDESK original = GetThreadDesktop(GetCurrentThreadId());
        ~Desktop() { if(owned && SetThreadDesktop(original))CloseDesktop(owned); }
    };
    thread_local Desktop current;
    // SendInput fails with ERROR_ACCESS_DENIED unless the thread's desktop handle was
    // opened with DESKTOP_JOURNALPLAYBACK (UAC, Winlogon, and Default after returning).
    HDESK next = OpenInputDesktop(0, FALSE, DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS | DESKTOP_SWITCHDESKTOP | DESKTOP_ENUMERATE | DESKTOP_CREATEWINDOW | DESKTOP_JOURNALPLAYBACK);
    if (!next) return -static_cast<int>(GetLastError());
    wchar_t old_name[256]{}, new_name[256]{}; DWORD bytes = 0;
    GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()), UOI_NAME, old_name, sizeof(old_name), &bytes);
    GetUserObjectInformationW(next, UOI_NAME, new_name, sizeof(new_name), &bytes);
    if (wcscmp(old_name, new_name) == 0) { CloseDesktop(next); return 0; }
    if (!SetThreadDesktop(next)) { DWORD e = GetLastError(); CloseDesktop(next); return -static_cast<int>(e); }
    if (current.owned) CloseDesktop(current.owned); current.owned = next; return 1;
}
int silli_desktop_changed() {
    HDESK next = OpenInputDesktop(0, FALSE, DESKTOP_READOBJECTS);
    if (!next) return 1;
    wchar_t current[256]{}, target[256]{}; DWORD bytes = 0;
    BOOL a = GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()), UOI_NAME, current, sizeof(current), &bytes);
    BOOL b = GetUserObjectInformationW(next, UOI_NAME, target, sizeof(target), &bytes);
    CloseDesktop(next); return !a || !b || wcscmp(current, target) != 0;
}
unsigned long silli_desktop_name(wchar_t* out,unsigned long cap){
    DWORD bytes=0;return GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()),UOI_NAME,out,cap*sizeof(wchar_t),&bytes)?0:GetLastError();
}
int silli_agent_stop_requested(unsigned long timeout) {
    Handle event(OpenEventW(SYNCHRONIZE, FALSE, stop_name(session_id()).c_str()));
    if (!event.h) return 1; // An agent may only live while its supervising service owns the event.
    return WaitForSingleObject(event.h, timeout) == WAIT_OBJECT_0;
}
unsigned long silli_request_sas() {
    if(!silli_is_system())return ERROR_ACCESS_DENIED;
    DWORD value=0,bytes=sizeof(value);
    if(RegGetValueW(HKEY_LOCAL_MACHINE,L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\System",L"SoftwareSASGeneration",RRF_RT_REG_DWORD,nullptr,&value,&bytes)!=ERROR_SUCCESS || !(value&1))return ERROR_ACCESS_DISABLED_BY_POLICY;
    Handle sas(OpenEventW(EVENT_MODIFY_STATE,FALSE,sas_name(session_id()).c_str()));
    if(!sas.h)return GetLastError();return SetEvent(sas.h)?0:GetLastError();
}
typedef unsigned long (*PipeHandler)(const unsigned char*, unsigned long, unsigned char*, unsigned long, void*);
unsigned long silli_pipe_serve(PipeHandler handler, void* context) {
    Security sec; if (!sec.sd) return GetLastError(); auto name = pipe_name();
    Handle pipe(CreateNamedPipeW(name.c_str(), PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
        PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 8192, 8192, 500, &sec.sa));
    if (pipe.h == INVALID_HANDLE_VALUE) return GetLastError();
    while (!silli_agent_stop_requested(0)) {
        Handle event(CreateEventW(nullptr, TRUE, FALSE, nullptr)); OVERLAPPED ov{}; ov.hEvent = event.h;
        BOOL connected = ConnectNamedPipe(pipe.h, &ov); DWORD e = connected ? 0 : GetLastError();
        if (!connected && e == ERROR_IO_PENDING) {
            while (WaitForSingleObject(event.h, 100) == WAIT_TIMEOUT && !silli_agent_stop_requested(0)) {}
            DWORD ignored = 0;
            if (silli_agent_stop_requested(0)) { CancelIoEx(pipe.h, &ov); GetOverlappedResult(pipe.h, &ov, &ignored, TRUE); break; }
            connected = GetOverlappedResult(pipe.h, &ov, &ignored, FALSE);
        } else if (e == ERROR_PIPE_CONNECTED) connected = TRUE;
        ULONG client_session = 0;
        if (connected && GetNamedPipeClientSessionId(pipe.h, &client_session) && client_session == session_id()) {
            unsigned char request[8192], response[8192]; DWORD n = 0, sent = 0;
            if (transfer(pipe.h, false, request, sizeof(request), n, 500)) {
                DWORD size = handler(request, n, response, sizeof(response), context);
                if (size && size <= sizeof(response)) transfer(pipe.h, true, response, size, sent, 500);
            }
        }
        DisconnectNamedPipe(pipe.h);
    }
    return 0;
}
unsigned long silli_pipe_query(const unsigned char* request, unsigned long size, unsigned char* response, unsigned long cap) {
    auto name = pipe_name();
    Handle pipe(CreateFileW(name.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING, FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, nullptr));
    if (pipe.h == INVALID_HANDLE_VALUE) return 0;
    DWORD mode = PIPE_READMODE_MESSAGE; if (!SetNamedPipeHandleState(pipe.h, &mode, nullptr, nullptr)) return 0;
    DWORD n = 0;
    if (!transfer(pipe.h, true, const_cast<unsigned char*>(request), size, n, 500) || n != size) return 0;
    return transfer(pipe.h, false, response, cap, n, 500) ? n : 0;
}
}
