// What melonDS asks of its frontend. A replay needs none of it.
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <string>

#include "Platform.h"
#include "SPI_Firmware.h"

namespace melonDS::Platform {
void SignalStop(StopReason r) { fprintf(stderr,"stop %d\n",(int)r); }
std::string GetLocalFilePath(const std::string& f) { return f; }
FileHandle* OpenFile(const std::string&, FileMode) { return nullptr; }
FileHandle* OpenLocalFile(const std::string&, FileMode) { return nullptr; }
bool FileExists(const std::string&) { return false; }
bool LocalFileExists(const std::string&) { return false; }
bool CheckFileWritable(const std::string&) { return false; }
bool CheckLocalFileWritable(const std::string&) { return false; }
bool CloseFile(FileHandle*) { return true; }
bool IsEndOfFile(FileHandle*) { return true; }
bool FileReadLine(char*,int,FileHandle*) { return false; }
u64 FilePosition(FileHandle*) { return 0; }
bool FileSeek(FileHandle*,s64,FileSeekOrigin) { return false; }
void FileRewind(FileHandle*) {}
u64 FileRead(void*,u64,u64,FileHandle*) { return 0; }
bool FileFlush(FileHandle*) { return true; }
u64 FileWrite(const void*,u64,u64,FileHandle*) { return 0; }
u64 FileWriteFormatted(FileHandle*,const char*,...) { return 0; }
u64 FileLength(FileHandle*) { return 0; }
void Log(LogLevel l,const char* f,...) { if(l<Error) return; va_list a; va_start(a,f); vfprintf(stderr,f,a); va_end(a); }
Thread* Thread_Create(std::function<void()>) { abort(); }
void Thread_Free(Thread*) {}
void Thread_Wait(Thread*) {}
Semaphore* Semaphore_Create() { return (Semaphore*)1; }
void Semaphore_Free(Semaphore*) {}
void Semaphore_Reset(Semaphore*) {}
void Semaphore_Wait(Semaphore*) {}
bool Semaphore_TryWait(Semaphore*,int) { return true; }
void Semaphore_Post(Semaphore*,int) {}
Mutex* Mutex_Create() { return (Mutex*)1; }
void Mutex_Free(Mutex*) {}
void Mutex_Lock(Mutex*) {}
void Mutex_Unlock(Mutex*) {}
bool Mutex_TryLock(Mutex*) { return true; }
void Sleep(u64) {}
u64 GetMSCount() { return 0; }
u64 GetUSCount() { return 0; }
void WriteNDSSave(const u8*,u32,u32,u32) {}
void WriteGBASave(const u8*,u32,u32,u32) {}
void WriteFirmware(const Firmware&,u32,u32) {}
void WriteDateTime(int,int,int,int,int,int) {}
void MP_Begin() {}
void MP_End() {}
int MP_SendPacket(u8*,int,u64) { return 0; }
int MP_RecvPacket(u8*,u64*) { return 0; }
int MP_SendCmd(u8*,int,u64) { return 0; }
int MP_SendReply(u8*,int,u64,u16) { return 0; }
int MP_SendAck(u8*,int,u64) { return 0; }
int MP_RecvHostPacket(u8*,u64*) { return 0; }
u16 MP_RecvReplies(u8*,u64,u16) { return 0; }
int LAN_SendPacket(u8*,int) { return 0; }
int LAN_RecvPacket(u8*) { return 0; }
void Camera_Start(int) {}
void Camera_Stop(int) {}
void Camera_CaptureFrame(int,u32*,int,int,bool) {}
void Mic_Start() {}
void Mic_Stop() {}
int Mic_ReadInput(s16*,int) { return 0; }
void Addon_RumbleStart(u32) {}
void Addon_RumbleStop() {}
DynamicLibrary* DynamicLibrary_Load(const char*) { return nullptr; }
void DynamicLibrary_Unload(DynamicLibrary*) {}
void* DynamicLibrary_LoadFunction(DynamicLibrary*,const char*) { return nullptr; }
}
namespace melonDS::Platform { bool MP_Init() { return true; }
void MP_DeInit() {}
bool LAN_Init() { return true; }
void LAN_DeInit() {} }
