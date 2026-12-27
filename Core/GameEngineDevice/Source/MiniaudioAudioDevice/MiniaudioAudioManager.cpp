/*
**	LiberatedCommander
**	Copyright 2026 LiberatedCommander Project
**
**	This program is free software: you can redistribute it and/or modify
**	it under the terms of the GNU General Public License as published by
**	the Free Software Foundation, either version 3 of the License, or
**	(at your option) any later version.
**
**	This program is distributed in the hope that it will be useful,
**	but WITHOUT ANY WARRANTY; without even the implied warranty of
**	MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
**	GNU General Public License for more details.
**
**	You should have received a copy of the GNU General Public License
**	along with this program.  If not, see <http://www.gnu.org/licenses/>.
*/

// FILE: MiniaudioAudioManager.cpp ////////////////////////////////////////////////////////////////
// Open-source audio backend powered by miniaudio (MIT-0 / Public Domain).
///////////////////////////////////////////////////////////////////////////////////////////////////

#include "Lib/BaseType.h"

#include "MiniaudioAudioDevice/MiniaudioAudioManager.h"

#include "Common/AudioAffect.h"
#include "Common/AudioEventInfo.h"
#include "Common/AudioEventRTS.h"
#include "Common/AudioHandleSpecialValues.h"
#include "Common/AudioRequest.h"
#include "Common/AudioSettings.h"
#include "Common/Debug.h"
#include "Common/FileSystem.h"
#include "Common/GameCommon.h"
#include "Common/GameSounds.h"
#include "Common/GlobalData.h"
#include "Common/file.h"
#include "GameClient/DebugDisplay.h"

#include <algorithm>
#include <cmath>
#include <cstring>
#include <unordered_map>

// Configure miniaudio before implementing it in this single translation unit.
#define MA_NO_ENCODING
#define MA_NO_GENERATION
#define MINIAUDIO_IMPLEMENTATION

#ifdef min
#undef min
#endif
#ifdef max
#undef max
#endif

#include "miniaudio.h"

//-------------------------------------------------------------------------------------------------
// Internal types
//-------------------------------------------------------------------------------------------------

static const char *const kDefaultProviderName = "Miniaudio Default Output";
static const UnsignedInt kFallbackCacheMaxBytes = 64u * 1024u * 1024u;
static const UnsignedInt kDefaultSampleCount2D = 32;
static const UnsignedInt kDefaultSampleCount3D = 32;
static const UnsignedInt kDefaultStreamCount = 4;

struct MAAudioBuffer
{
	std::vector<char> bytes;
	AsciiString filename;
	UnsignedInt openCount;

	MAAudioBuffer() : openCount(0) {}
};

struct MAPlayingAudio
{
	RefCountPtr<DynamicAudioEventRTS> m_audioEventRTS;
	std::shared_ptr<MAAudioBuffer> m_buffer;
	void *m_file; // Opaque key matching MAAudioBuffer* for closeAnySamplesUsingFile()
	ma_decoder *m_decoder;
	ma_sound *m_sound;
	MAPlayingAudioType m_type;
	MAPlayingStatus m_status;
	Short m_framesFaded;
	Bool m_fade;
	Bool m_paused;
	Bool m_ambientPaused;
	Bool m_rerequestOnNextUpdate;
	Bool m_requestStop;
	Bool m_isLoopingStream;
	ma_uint64 m_lastCursorFrames;
	Int m_musicLoopCount;

	MAPlayingAudio()
		: m_audioEventRTS(nullptr)
		, m_buffer(nullptr)
		, m_file(nullptr)
		, m_decoder(nullptr)
		, m_sound(nullptr)
		, m_type(MA_PAT_INVALID)
		, m_status(MA_PS_Playing)
		, m_framesFaded(0)
		, m_fade(FALSE)
		, m_paused(FALSE)
		, m_ambientPaused(FALSE)
		, m_rerequestOnNextUpdate(FALSE)
		, m_requestStop(FALSE)
		, m_isLoopingStream(FALSE)
		, m_lastCursorFrames(0)
		, m_musicLoopCount(0)
	{}
};

//-------------------------------------------------------------------------------------------------
// Custom ma_vfs backed by TheFileSystem (loose files + .big archives), mutex-guarded for safety.
//-------------------------------------------------------------------------------------------------

struct MiniaudioVFS
{
	ma_vfs_callbacks cb; // MUST be first member
	CriticalSectionClass mutex;
};

static ma_result maVfsOnOpen(ma_vfs *pVFS, const char *pFilePath, ma_uint32 openMode, ma_vfs_file *pFile)
{
	if (!pVFS || !pFilePath || !pFile || !TheFileSystem)
		return MA_INVALID_ARGS;

	if ((openMode & MA_OPEN_MODE_WRITE) != 0)
		return MA_ACCESS_DENIED;

	MiniaudioVFS *vfs = static_cast<MiniaudioVFS*>(pVFS);
	CriticalSectionClass::LockClass lock(vfs->mutex);

	File *file = TheFileSystem->openFile(pFilePath, File::READ | File::STREAMING);
	if (!file)
		return MA_DOES_NOT_EXIST;

	*pFile = static_cast<ma_vfs_file>(file);
	return MA_SUCCESS;
}

static ma_result maVfsOnOpenW(ma_vfs *pVFS, const wchar_t *pFilePath, ma_uint32 openMode, ma_vfs_file *pFile)
{
	if (!pVFS || !pFilePath || !pFile)
		return MA_INVALID_ARGS;

	char utf8Path[1024];
	int len = 0;
#ifdef _WIN32
	len = WideCharToMultiByte(CP_UTF8, 0, pFilePath, -1, utf8Path, static_cast<int>(sizeof(utf8Path)), nullptr, nullptr);
#else
	len = static_cast<int>(std::wcstombs(utf8Path, pFilePath, sizeof(utf8Path) - 1));
	if (len >= 0)
		utf8Path[len] = '\0';
#endif
	if (len <= 0)
		return MA_INVALID_FILE;

	return maVfsOnOpen(pVFS, utf8Path, openMode, pFile);
}

static ma_result maVfsOnClose(ma_vfs *pVFS, ma_vfs_file file)
{
	if (!pVFS || !file)
		return MA_INVALID_ARGS;

	MiniaudioVFS *vfs = static_cast<MiniaudioVFS*>(pVFS);
	CriticalSectionClass::LockClass lock(vfs->mutex);

	File *f = static_cast<File*>(file);
	f->close();
	return MA_SUCCESS;
}

static ma_result maVfsOnRead(ma_vfs *pVFS, ma_vfs_file file, void *pDst, size_t sizeInBytes, size_t *pBytesRead)
{
	if (!pVFS || !file || !pDst)
		return MA_INVALID_ARGS;

	MiniaudioVFS *vfs = static_cast<MiniaudioVFS*>(pVFS);
	CriticalSectionClass::LockClass lock(vfs->mutex);

	File *f = static_cast<File*>(file);
	Int bytesRead = f->read(pDst, static_cast<Int>(sizeInBytes));
	if (bytesRead < 0)
	{
		if (pBytesRead)
			*pBytesRead = 0;
		return MA_IO_ERROR;
	}

	if (pBytesRead)
		*pBytesRead = static_cast<size_t>(bytesRead);

	if (bytesRead == 0 && sizeInBytes > 0)
		return MA_AT_END;

	return MA_SUCCESS;
}

static ma_result maVfsOnSeek(ma_vfs *pVFS, ma_vfs_file file, ma_int64 offset, ma_seek_origin origin)
{
	if (!pVFS || !file)
		return MA_INVALID_ARGS;

	File::seekMode mode = File::START;
	switch (origin)
	{
	case ma_seek_origin_start:   mode = File::START;   break;
	case ma_seek_origin_current: mode = File::CURRENT; break;
	case ma_seek_origin_end:     mode = File::END;     break;
	default: return MA_INVALID_ARGS;
	}

	MiniaudioVFS *vfs = static_cast<MiniaudioVFS*>(pVFS);
	CriticalSectionClass::LockClass lock(vfs->mutex);

	File *f = static_cast<File*>(file);
	Int newPos = f->seek(static_cast<Int>(offset), mode);
	return (newPos >= 0) ? MA_SUCCESS : MA_IO_ERROR;
}

static ma_result maVfsOnTell(ma_vfs *pVFS, ma_vfs_file file, ma_int64 *pCursor)
{
	if (!pVFS || !file || !pCursor)
		return MA_INVALID_ARGS;

	MiniaudioVFS *vfs = static_cast<MiniaudioVFS*>(pVFS);
	CriticalSectionClass::LockClass lock(vfs->mutex);

	File *f = static_cast<File*>(file);
	Int pos = f->position();
	if (pos < 0)
		return MA_IO_ERROR;

	*pCursor = static_cast<ma_int64>(pos);
	return MA_SUCCESS;
}

static ma_result maVfsOnInfo(ma_vfs *pVFS, ma_vfs_file file, ma_file_info *pInfo)
{
	if (!pVFS || !file || !pInfo)
		return MA_INVALID_ARGS;

	MiniaudioVFS *vfs = static_cast<MiniaudioVFS*>(pVFS);
	CriticalSectionClass::LockClass lock(vfs->mutex);

	File *f = static_cast<File*>(file);
	Int fileSize = f->size();
	if (fileSize < 0)
		return MA_IO_ERROR;

	pInfo->sizeInBytes = static_cast<ma_uint64>(fileSize);
	return MA_SUCCESS;
}

struct MiniaudioEngineState
{
	MiniaudioVFS vfs;
	ma_engine engine;
};

//-------------------------------------------------------------------------------------------------
// Helper: read an entire file from TheFileSystem on the game thread.
// Zero FileSystem/BIGFileSystem calls ever happen on the miniaudio audio thread.
//-------------------------------------------------------------------------------------------------

static Bool readFileBytesFromVFS(const AsciiString& filename, std::vector<char>& outBytes)
{
	outBytes.clear();
	if (filename.isEmpty() || !TheFileSystem)
		return FALSE;

	File *file = TheFileSystem->openFile(filename.str(), File::READ | File::STREAMING);
	if (!file)
		return FALSE;

	Int fileSize = file->size();
	if (fileSize <= 0)
	{
		file->close();
		return FALSE;
	}

	outBytes.resize(static_cast<size_t>(fileSize));
	size_t totalRead = 0;
	while (totalRead < static_cast<size_t>(fileSize))
	{
		Int chunk = file->read(outBytes.data() + totalRead, static_cast<Int>(static_cast<size_t>(fileSize) - totalRead));
		if (chunk <= 0)
			break;
		totalRead += static_cast<size_t>(chunk);
	}
	file->close();

	if (totalRead == 0)
	{
		outBytes.clear();
		return FALSE;
	}

	outBytes.resize(totalRead);
	return TRUE;
}

static AsciiString getPortionFilename(AudioEventRTS *event)
{
	if (!event)
		return AsciiString::TheEmptyString;

	switch (event->getNextPlayPortion())
	{
	case PP_Attack: return event->getAttackFilename();
	case PP_Sound:  return event->getFilename();
	case PP_Decay:  return event->getDecayFilename();
	case PP_Done:
	default:
		return AsciiString::TheEmptyString;
	}
}

//-------------------------------------------------------------------------------------------------
// In-memory byte cache for repeated 2D/3D SFX (refcounted via std::shared_ptr).
//-------------------------------------------------------------------------------------------------

class MAAudioFileCache
{
public:
	MAAudioFileCache()
		: m_currentlyUsedSize(0)
		, m_maxSize(kFallbackCacheMaxBytes)
	{}

	void setMaxSize(UnsignedInt size)
	{
		m_maxSize = (size > 0) ? size : kFallbackCacheMaxBytes;
	}

	UnsignedInt getCurrentlyUsedSize() const { return m_currentlyUsedSize; }
	UnsignedInt getMaxSize() const { return m_maxSize; }

	void clear()
	{
		m_entries.clear();
		m_currentlyUsedSize = 0;
	}

	std::shared_ptr<MAAudioBuffer> load(const AsciiString& filename, AudioManager *owner)
	{
		if (filename.isEmpty())
			return nullptr;

		auto it = m_entries.find(filename);
		if (it != m_entries.end())
		{
			++it->second->openCount;
			return it->second;
		}

		auto buf = std::make_shared<MAAudioBuffer>();
		buf->filename = filename;
		if (!readFileBytesFromVFS(filename, buf->bytes))
		{
			DEBUG_ASSERTLOG(filename.isEmpty(), ("MiniaudioAudioManager: Missing audio file '%s'", filename.str()));
			return nullptr;
		}

		const UnsignedInt fileSize = static_cast<UnsignedInt>(buf->bytes.size());
		buf->openCount = 1;

		// Very large individual files bypass the cache rather than failing to play.
		if (fileSize > m_maxSize)
			return buf;

		while (m_currentlyUsedSize + fileSize > m_maxSize)
		{
			if (!evictOneUnused(owner))
				break;
		}

		m_entries[filename] = buf;
		m_currentlyUsedSize += fileSize;
		return buf;
	}

	void release(const std::shared_ptr<MAAudioBuffer>& buf)
	{
		if (!buf)
			return;
		if (buf->openCount > 0)
			--buf->openCount;
	}

private:
	Bool evictOneUnused(AudioManager * /*owner*/)
	{
		for (auto it = m_entries.begin(); it != m_entries.end(); ++it)
		{
			if (it->second->openCount == 0)
			{
				const UnsignedInt sz = static_cast<UnsignedInt>(it->second->bytes.size());
				m_currentlyUsedSize = (m_currentlyUsedSize >= sz) ? (m_currentlyUsedSize - sz) : 0;
				m_entries.erase(it);
				return TRUE;
			}
		}
		return FALSE;
	}

	typedef std::hash_map<AsciiString, std::shared_ptr<MAAudioBuffer>, rts::hash<AsciiString>, rts::equal_to<AsciiString>> EntryMap;
	EntryMap m_entries;
	UnsignedInt m_currentlyUsedSize;
	UnsignedInt m_maxSize;
};

//-------------------------------------------------------------------------------------------------
// MiniaudioAudioManager implementation
//-------------------------------------------------------------------------------------------------

MiniaudioAudioManager::MiniaudioAudioManager()
	: m_state(nullptr)
	, m_audioCache(NEW MAAudioFileCache)
	, m_selectedProvider(PROVIDER_ERROR)
	, m_selectedSpeakerType(0)
	, m_num2DSamples(0)
	, m_num3DSamples(0)
	, m_numStreams(0)
	, m_deviceOpened(FALSE)
	, m_engineInitialized(FALSE)
	, m_ambientPaused(FALSE)
{
}

//-------------------------------------------------------------------------------------------------
MiniaudioAudioManager::~MiniaudioAudioManager()
{
	closeDevice();
	delete m_audioCache;
	m_audioCache = nullptr;
}

//-------------------------------------------------------------------------------------------------
#if defined(RTS_DEBUG)
void MiniaudioAudioManager::audioDebugDisplay(DebugDisplayInterface *dd, void * /*userData*/, FILE *fp)
{
	auto emit = [&](const char *line)
	{
		if (dd)
			dd->printf("%s\n", line);
		if (fp)
			fprintf(fp, "%s\n", line);
	};

	char buf[256];
	snprintf(buf, sizeof(buf), "Miniaudio v%s  Device: %s  Cache: %u/%u bytes",
		MA_VERSION_STRING,
		m_engineInitialized ? "Open" : "Closed/Unavailable",
		m_audioCache ? m_audioCache->getCurrentlyUsedSize() : 0u,
		m_audioCache ? m_audioCache->getMaxSize() : 0u);
	emit(buf);

	snprintf(buf, sizeof(buf), "Playing: 2D=%u/%u  3D=%u/%u  Streams=%u/%u",
		static_cast<UnsignedInt>(m_playingSounds.size()), m_num2DSamples,
		static_cast<UnsignedInt>(m_playing3DSounds.size()), m_num3DSamples,
		static_cast<UnsignedInt>(m_playingStreams.size()), m_numStreams);
	emit(buf);

	snprintf(buf, sizeof(buf), "Volume: Sound=%d  3D=%d  Speech=%d  Music=%d",
		REAL_TO_INT(m_soundVolume * 100.0f),
		REAL_TO_INT(m_sound3DVolume * 100.0f),
		REAL_TO_INT(m_speechVolume * 100.0f),
		REAL_TO_INT(m_musicVolume * 100.0f));
	emit(buf);
}
#endif

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::init()
{
	AudioManager::init();

	if (m_audioCache)
		m_audioCache->setMaxSize(getAudioSettings()->m_maxCacheSize);

	openDevice();
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::postProcessLoad()
{
	AudioManager::postProcessLoad();
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::reset()
{
	AudioManager::reset();
	stopAllAudioImmediately();
	removeAllAudioRequests();
	removeLevelSpecificAudioEventInfos();
	m_ambientPaused = FALSE;
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::update()
{
	AudioManager::update();
	setDeviceListenerPosition();
	processRequestList();
	processPlayingList();
	processFadingList();
	updateForcePlayedList();
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::openDevice()
{
	if (m_deviceOpened)
		return;

	if (!TheGlobalData->m_audioOn)
	{
		DEBUG_LOG(("MiniaudioAudioManager: Audio disabled by GlobalData; skipping device open."));
		return;
	}

	m_deviceOpened = TRUE;
	m_selectedSpeakerType = translateSpeakerTypeToUnsignedInt(m_prefSpeaker);

	m_state = new MiniaudioEngineState();
	std::memset(&m_state->vfs.cb, 0, sizeof(m_state->vfs.cb));
	m_state->vfs.cb.onOpen  = maVfsOnOpen;
	m_state->vfs.cb.onOpenW = maVfsOnOpenW;
	m_state->vfs.cb.onClose = maVfsOnClose;
	m_state->vfs.cb.onRead  = maVfsOnRead;
	m_state->vfs.cb.onSeek  = maVfsOnSeek;
	m_state->vfs.cb.onTell  = maVfsOnTell;
	m_state->vfs.cb.onInfo  = maVfsOnInfo;

	ma_engine_config config = ma_engine_config_init();
	config.pResourceManagerVFS = &m_state->vfs;
	config.listenerCount = 1;

	const AudioSettings *settings = getAudioSettings();
	if (settings->m_outputRate > 0)
		config.sampleRate = static_cast<ma_uint32>(settings->m_outputRate);
	if (settings->m_outputChannels > 0)
		config.channels = static_cast<ma_uint32>(settings->m_outputChannels);

	ma_result res = ma_engine_init(&config, &m_state->engine);
	if (res != MA_SUCCESS)
	{
		DEBUG_LOG(("MiniaudioAudioManager: Failed to open audio device (ma_result=%d). Running silently.", static_cast<int>(res)));
		delete m_state;
		m_state = nullptr;
		m_deviceOpened = FALSE;
		m_engineInitialized = FALSE;
		m_selectedProvider = PROVIDER_ERROR;
		m_num2DSamples = 0;
		m_num3DSamples = 0;
		m_numStreams = 0;
		setOn(FALSE, AudioAffect_All);
		return;
	}

	m_engineInitialized = TRUE;
	m_selectedProvider = 0;
	m_num2DSamples = (settings->m_sampleCount2D > 0) ? static_cast<UnsignedInt>(settings->m_sampleCount2D) : kDefaultSampleCount2D;
	m_num3DSamples = (settings->m_sampleCount3D > 0) ? static_cast<UnsignedInt>(settings->m_sampleCount3D) : kDefaultSampleCount3D;
	m_numStreams   = (settings->m_streamCount > 0)   ? static_cast<UnsignedInt>(settings->m_streamCount)   : kDefaultStreamCount;

	ma_engine_listener_set_world_up(&m_state->engine, 0, 0.0f, 0.0f, 1.0f);
	setDeviceListenerPosition();

	refreshCachedVariables();
	DEBUG_LOG(("MiniaudioAudioManager: Opened audio device (miniaudio v%s, %u 2D / %u 3D / %u streams).",
		MA_VERSION_STRING, m_num2DSamples, m_num3DSamples, m_numStreams));
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::closeDevice()
{
	stopAllAudioImmediately();

	if (m_audioCache)
		m_audioCache->clear();

	if (m_state)
	{
		if (m_engineInitialized)
		{
			ma_engine_uninit(&m_state->engine);
			m_engineInitialized = FALSE;
			DEBUG_LOG(("MiniaudioAudioManager: Closed audio device."));
		}
		delete m_state;
		m_state = nullptr;
	}

	m_deviceOpened = FALSE;
	m_selectedProvider = PROVIDER_ERROR;
	m_num2DSamples = 0;
	m_num3DSamples = 0;
	m_numStreams = 0;
}

//-------------------------------------------------------------------------------------------------
void *MiniaudioAudioManager::getDevice()
{
	return m_engineInitialized && m_state ? static_cast<void*>(&m_state->engine) : nullptr;
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::notifyOfAudioCompletion(UnsignedInt /*audioCompleted*/, UnsignedInt /*flags*/)
{
	// Completion is polled safely on the game thread in processPlayingList().
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::stopAudioMatching(std::list<MAPlayingAudio*>& list, AudioAffect which, Bool isStreamList)
{
	for (MAPlayingAudio *playing : list)
	{
		if (!isStreamList)
		{
			stopPlayingAudio(playing);
			continue;
		}
		const AudioEventInfo *info = playing->m_audioEventRTS ? playing->m_audioEventRTS->getAudioEventInfo() : nullptr;
		if (!info)
		{
			stopPlayingAudio(playing);
			continue;
		}
		if (info->m_soundType == AT_Music)
		{
			if (BitIsSet(which, AudioAffect_Music))
				stopPlayingAudio(playing);
		}
		else
		{
			if (BitIsSet(which, AudioAffect_Speech))
				stopPlayingAudio(playing);
		}
	}
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::stopAudio(AudioAffect which)
{
	if (BitIsSet(which, AudioAffect_Sound))
		stopAudioMatching(m_playingSounds, which, FALSE);

	if (BitIsSet(which, AudioAffect_Sound3D))
		stopAudioMatching(m_playing3DSounds, which, FALSE);

	if (BitIsSet(which, AudioAffect_Speech | AudioAffect_Music))
		stopAudioMatching(m_playingStreams, which, TRUE);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::pauseOrResumeList(std::list<MAPlayingAudio*>& list, AudioAffect which, Bool isStreamList, Bool pause)
{
	for (MAPlayingAudio *playing : list)
	{
		if (playing->m_status != MA_PS_Playing || !playing->m_sound)
			continue;

		if (isStreamList)
		{
			const AudioEventInfo *info = playing->m_audioEventRTS ? playing->m_audioEventRTS->getAudioEventInfo() : nullptr;
			if (!info)
				continue;
			if (info->m_soundType == AT_Music)
			{
				if (!BitIsSet(which, AudioAffect_Music))
					continue;
			}
			else
			{
				if (!BitIsSet(which, AudioAffect_Speech))
					continue;
			}
		}

		if (pause)
		{
			ma_sound_stop(playing->m_sound);
			playing->m_paused = TRUE;
		}
		else if (playing->m_paused)
		{
			ma_sound_start(playing->m_sound);
			playing->m_paused = FALSE;
		}
	}
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::pauseAudio(AudioAffect which)
{
	if (BitIsSet(which, AudioAffect_Sound))
		pauseOrResumeList(m_playingSounds, which, FALSE, TRUE);

	if (BitIsSet(which, AudioAffect_Sound3D))
		pauseOrResumeList(m_playing3DSounds, which, FALSE, TRUE);

	if (BitIsSet(which, AudioAffect_Speech | AudioAffect_Music))
		pauseOrResumeList(m_playingStreams, which, TRUE, TRUE);

	// Discard pending play requests while pausing, matching MilesAudioManager behavior.
	for (auto it = m_audioRequests.begin(); it != m_audioRequests.end(); )
	{
		AudioRequest *req = *it;
		if (req->m_request == AR_Play)
		{
			deleteInstance(req);
			it = m_audioRequests.erase(it);
		}
		else
		{
			++it;
		}
	}
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::resumeAudio(AudioAffect which)
{
	if (BitIsSet(which, AudioAffect_Sound))
		pauseOrResumeList(m_playingSounds, which, FALSE, FALSE);

	if (BitIsSet(which, AudioAffect_Sound3D))
		pauseOrResumeList(m_playing3DSounds, which, FALSE, FALSE);

	if (BitIsSet(which, AudioAffect_Speech | AudioAffect_Music))
		pauseOrResumeList(m_playingStreams, which, TRUE, FALSE);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::pauseAmbient(Bool shouldPause)
{
	if (m_ambientPaused == shouldPause)
		return;
	m_ambientPaused = shouldPause;

	auto applyList = [shouldPause](std::list<MAPlayingAudio*>& list)
	{
		for (MAPlayingAudio *playing : list)
		{
			if (playing->m_status != MA_PS_Playing || !playing->m_sound || !playing->m_audioEventRTS)
				continue;
			const AudioEventInfo *info = playing->m_audioEventRTS->getAudioEventInfo();
			if (!info || !BitIsSet(info->m_control, AC_LOOP) || !BitIsSet(info->m_type, ST_WORLD))
				continue;

			if (shouldPause)
			{
				ma_sound_stop(playing->m_sound);
				playing->m_ambientPaused = TRUE;
			}
			else if (playing->m_ambientPaused)
			{
				if (!playing->m_paused)
					ma_sound_start(playing->m_sound);
				playing->m_ambientPaused = FALSE;
			}
		}
	};

	applyList(m_playing3DSounds);
	applyList(m_playingSounds);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::killAudioEventImmediately(AudioHandle audioEvent)
{
	for (auto it = m_audioRequests.begin(); it != m_audioRequests.end(); ++it)
	{
		AudioRequest *req = *it;
		if (req->m_pendingEvent && req->m_pendingEvent->getPlayingHandle() == audioEvent)
		{
			deleteInstance(req);
			m_audioRequests.erase(it);
			return;
		}
	}

	auto killInList = [this, audioEvent](std::list<MAPlayingAudio*>& list) -> Bool
	{
		for (MAPlayingAudio *playing : list)
		{
			if (playing->m_audioEventRTS && playing->m_audioEventRTS->getPlayingHandle() == audioEvent)
			{
				stopPlayingAudio(playing);
				return TRUE;
			}
		}
		return FALSE;
	};

	if (killInList(m_playing3DSounds)) return;
	if (killInList(m_playingSounds))   return;
	killInList(m_playingStreams);
}

//-------------------------------------------------------------------------------------------------
Bool MiniaudioAudioManager::isCurrentlyPlaying(AudioHandle handle)
{
	auto checkList = [handle](const std::list<MAPlayingAudio*>& list) -> Bool
	{
		for (const MAPlayingAudio *playing : list)
		{
			if (playing->m_status != MA_PS_Playing && !playing->m_rerequestOnNextUpdate)
				continue;
			if (playing->m_audioEventRTS && playing->m_audioEventRTS->getPlayingHandle() == handle)
				return TRUE;
		}
		return FALSE;
	};

	if (checkList(m_playingSounds))   return TRUE;
	if (checkList(m_playing3DSounds)) return TRUE;
	if (checkList(m_playingStreams))  return TRUE;

	for (const AudioRequest *req : m_audioRequests)
	{
		if (req->m_pendingEvent && req->m_pendingEvent->getPlayingHandle() == handle)
			return TRUE;
	}

	return FALSE;
}

//-------------------------------------------------------------------------------------------------
AsciiString MiniaudioAudioManager::nextMusicTrack()
{
	AsciiString trackName;
	if (MAPlayingAudio *playing = findActiveMusic())
		trackName = playing->m_audioEventRTS->getEventName();

	TheAudio->removeAudioEvent(AHSV_StopTheMusic);
	trackName = nextTrackName(trackName);
	AudioEventRTS newTrack(trackName);
	TheAudio->addAudioEvent(&newTrack);
	return trackName;
}

//-------------------------------------------------------------------------------------------------
AsciiString MiniaudioAudioManager::prevMusicTrack()
{
	AsciiString trackName;
	if (MAPlayingAudio *playing = findActiveMusic())
		trackName = playing->m_audioEventRTS->getEventName();

	TheAudio->removeAudioEvent(AHSV_StopTheMusic);
	trackName = prevTrackName(trackName);
	AudioEventRTS newTrack(trackName);
	TheAudio->addAudioEvent(&newTrack);
	return trackName;
}

//-------------------------------------------------------------------------------------------------
Bool MiniaudioAudioManager::isMusicPlaying() const
{
	return findActiveMusic() != nullptr;
}

//-------------------------------------------------------------------------------------------------
Bool MiniaudioAudioManager::hasMusicTrackCompleted(const AsciiString& trackName, Int numberOfTimes) const
{
	if (const MAPlayingAudio *playing = findActiveMusic(&trackName))
	{
		if (playing->m_musicLoopCount >= numberOfTimes)
			return TRUE;
	}
	return FALSE;
}

//-------------------------------------------------------------------------------------------------
UnsignedInt MiniaudioAudioManager::getProviderCount() const
{
	return m_engineInitialized ? 1u : 0u;
}

//-------------------------------------------------------------------------------------------------
AsciiString MiniaudioAudioManager::getProviderName(UnsignedInt providerNum) const
{
	if (m_engineInitialized && providerNum == 0)
		return AsciiString(kDefaultProviderName);
	return AsciiString::TheEmptyString;
}

//-------------------------------------------------------------------------------------------------
UnsignedInt MiniaudioAudioManager::getProviderIndex(AsciiString providerName) const
{
	if (m_engineInitialized && providerName == kDefaultProviderName)
		return 0u;
	return m_engineInitialized ? 0u : PROVIDER_ERROR;
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::selectProvider(UnsignedInt providerNdx)
{
	if (m_engineInitialized && providerNdx == 0)
		m_selectedProvider = 0;
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::unselectProvider()
{
	// Miniaudio manages a single output device opened/closed with openDevice()/closeDevice().
}

//-------------------------------------------------------------------------------------------------
UnsignedInt MiniaudioAudioManager::getSelectedProvider() const
{
	return m_selectedProvider;
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::setSpeakerType(UnsignedInt speakerType)
{
	m_selectedSpeakerType = speakerType;
}

//-------------------------------------------------------------------------------------------------
UnsignedInt MiniaudioAudioManager::getSpeakerType()
{
	return m_selectedSpeakerType;
}

//-------------------------------------------------------------------------------------------------
UnsignedInt MiniaudioAudioManager::getNum2DSamples() const { return m_num2DSamples; }
UnsignedInt MiniaudioAudioManager::getNum3DSamples() const { return m_num3DSamples; }
UnsignedInt MiniaudioAudioManager::getNumStreams() const   { return m_numStreams; }

//-------------------------------------------------------------------------------------------------
UnsignedInt MiniaudioAudioManager::getNumAvailable2DSamples() const
{
	const UnsignedInt used = static_cast<UnsignedInt>(m_playingSounds.size());
	return (m_num2DSamples > used) ? (m_num2DSamples - used) : 0u;
}

//-------------------------------------------------------------------------------------------------
UnsignedInt MiniaudioAudioManager::getNumAvailable3DSamples() const
{
	const UnsignedInt used = static_cast<UnsignedInt>(m_playing3DSounds.size());
	return (m_num3DSamples > used) ? (m_num3DSamples - used) : 0u;
}

//-------------------------------------------------------------------------------------------------
Bool MiniaudioAudioManager::doesViolateLimit(AudioEventRTS *event) const
{
	if (!event || !event->getAudioEventInfo())
		return FALSE;

	const Int limit = event->getAudioEventInfo()->m_limit;
	if (limit == 0)
		return FALSE;

	Int totalCount = 0;
	Int totalRequestCount = 0;

	const std::list<MAPlayingAudio*>& list = event->isPositionalAudio() ? m_playing3DSounds : m_playingSounds;
	for (const MAPlayingAudio *playing : list)
	{
		if (playing->m_status != MA_PS_Playing && !playing->m_rerequestOnNextUpdate)
			continue;
		if (playing->m_audioEventRTS && playing->m_audioEventRTS->getEventName() == event->getEventName())
		{
			if (totalCount == 0)
				event->setHandleToKill(playing->m_audioEventRTS->getPlayingHandle());
			++totalCount;
		}
	}

	for (const AudioRequest *req : m_audioRequests)
	{
		if (req->m_pendingEvent && req->m_pendingEvent->getEventName() == event->getEventName())
		{
			++totalRequestCount;
			++totalCount;
		}
	}

	if (event->getAudioEventInfo()->m_control & AC_INTERRUPT)
	{
		if (totalRequestCount < limit)
		{
			const Int totalPlayingCount = totalCount - totalRequestCount;
			if (totalRequestCount + totalPlayingCount < limit)
				event->setHandleToKill(0);
			return FALSE;
		}
	}

	if (totalCount < limit)
	{
		event->setHandleToKill(0);
		return FALSE;
	}

	return TRUE;
}

//-------------------------------------------------------------------------------------------------
Bool MiniaudioAudioManager::isPlayingLowerPriority(AudioEventRTS *event) const
{
	if (!event || !event->getAudioEventInfo())
		return FALSE;

	const AudioPriority priority = event->getAudioEventInfo()->m_priority;
	if (priority == AP_LOWEST)
		return FALSE;

	const std::list<MAPlayingAudio*>& list = event->isPositionalAudio() ? m_playing3DSounds : m_playingSounds;
	for (const MAPlayingAudio *playing : list)
	{
		if (playing->m_status != MA_PS_Playing || !playing->m_audioEventRTS)
			continue;
		const AudioEventInfo *info = playing->m_audioEventRTS->getAudioEventInfo();
		if (info && info->m_priority < priority)
			return TRUE;
	}

	return FALSE;
}

//-------------------------------------------------------------------------------------------------
Bool MiniaudioAudioManager::isPlayingAlready(AudioEventRTS *event) const
{
	if (!event)
		return FALSE;

	const std::list<MAPlayingAudio*>& list = event->isPositionalAudio() ? m_playing3DSounds : m_playingSounds;
	for (const MAPlayingAudio *playing : list)
	{
		if (playing->m_status != MA_PS_Playing || !playing->m_audioEventRTS)
			continue;
		if (playing->m_audioEventRTS->getEventName() == event->getEventName())
			return TRUE;
	}

	return FALSE;
}

//-------------------------------------------------------------------------------------------------
Bool MiniaudioAudioManager::isObjectPlayingVoice(UnsignedInt objID) const
{
	if (objID == 0)
		return FALSE;

	auto check = [objID](const std::list<MAPlayingAudio*>& list) -> Bool
	{
		for (const MAPlayingAudio *playing : list)
		{
			if (playing->m_status != MA_PS_Playing || !playing->m_audioEventRTS)
				continue;
			const AudioEventInfo *info = playing->m_audioEventRTS->getAudioEventInfo();
			if (playing->m_audioEventRTS->getObjectID() == objID && info && (info->m_type & ST_VOICE))
				return TRUE;
		}
		return FALSE;
	};

	return check(m_playingSounds) || check(m_playing3DSounds);
}

//-------------------------------------------------------------------------------------------------
AudioEventRTS *MiniaudioAudioManager::findLowestPrioritySound(AudioEventRTS *event)
{
	if (!event || !event->getAudioEventInfo())
		return nullptr;

	const AudioPriority priority = event->getAudioEventInfo()->m_priority;
	if (priority == AP_LOWEST)
		return nullptr;

	AudioEventRTS *lowestEvent = nullptr;
	AudioPriority lowestPriority = priority;

	const std::list<MAPlayingAudio*>& list = event->isPositionalAudio() ? m_playing3DSounds : m_playingSounds;
	for (MAPlayingAudio *playing : list)
	{
		if (playing->m_status != MA_PS_Playing || !playing->m_audioEventRTS)
			continue;
		const AudioEventInfo *info = playing->m_audioEventRTS->getAudioEventInfo();
		if (info && info->m_priority < lowestPriority)
		{
			lowestEvent = playing->m_audioEventRTS.Peek();
			lowestPriority = info->m_priority;
			if (lowestPriority == AP_LOWEST)
				return lowestEvent;
		}
	}
	return lowestEvent;
}

//-------------------------------------------------------------------------------------------------
Bool MiniaudioAudioManager::killLowestPrioritySoundImmediately(AudioEventRTS *event)
{
	AudioEventRTS *lowest = findLowestPrioritySound(event);
	if (!lowest)
		return FALSE;

	std::list<MAPlayingAudio*>& list = event->isPositionalAudio() ? m_playing3DSounds : m_playingSounds;
	for (MAPlayingAudio *playing : list)
	{
		if (playing->m_status != MA_PS_Playing)
			continue;
		if (playing->m_audioEventRTS.Peek() == lowest)
		{
			stopPlayingAudio(playing);
			return TRUE;
		}
	}
	return FALSE;
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::adjustVolumeOfPlayingAudio(AsciiString eventName, Real newVolume)
{
	auto apply = [this, &eventName, newVolume](std::list<MAPlayingAudio*>& list)
	{
		for (MAPlayingAudio *playing : list)
		{
			if (playing->m_status != MA_PS_Playing || !playing->m_audioEventRTS)
				continue;
			AudioEventRTS *ev = playing->m_audioEventRTS.Peek();
			if (ev->getEventName() == eventName)
			{
				ev->setVolume(newVolume);
				if (playing->m_sound)
					ma_sound_set_volume(playing->m_sound, getEffectiveVolume(ev));
			}
		}
	};

	apply(m_playingSounds);
	apply(m_playing3DSounds);
	apply(m_playingStreams);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::removePlayingAudio(AsciiString eventName)
{
	auto removeMatching = [this, &eventName](std::list<MAPlayingAudio*>& list)
	{
		for (MAPlayingAudio *playing : list)
		{
			if (playing->m_audioEventRTS && playing->m_audioEventRTS->getEventName() == eventName)
				stopPlayingAudio(playing);
		}
	};

	removeMatching(m_playingSounds);
	removeMatching(m_playing3DSounds);
	removeMatching(m_playingStreams);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::removeAllDisabledAudio()
{
	auto removeZero = [this](std::list<MAPlayingAudio*>& list)
	{
		for (MAPlayingAudio *playing : list)
		{
			if (playing->m_audioEventRTS && playing->m_audioEventRTS->getVolume() == 0.0f)
				stopPlayingAudio(playing);
		}
	};

	removeZero(m_playingSounds);
	removeZero(m_playing3DSounds);
	removeZero(m_playingStreams);
}

//-------------------------------------------------------------------------------------------------
void *MiniaudioAudioManager::getHandleForBink()
{
	return nullptr;
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::releaseHandleForBink()
{
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::friend_forcePlayAudioEventRTS(const AudioEventRTS *eventToPlay)
{
	if (!m_engineInitialized || !m_state || !eventToPlay)
		return;

	if (!eventToPlay->getAudioEventInfo())
	{
		getInfoForAudioEvent(eventToPlay);
		if (!eventToPlay->getAudioEventInfo())
		{
			DEBUG_CRASH(("No info for forced audio event '%s'", eventToPlay->getEventName().str()));
			return;
		}
	}

	switch (eventToPlay->getAudioEventInfo()->m_soundType)
	{
	case AT_Music:
		if (!isOn(AudioAffect_Music)) return;
		break;
	case AT_SoundEffect:
		if (!isOn(AudioAffect_Sound) || !isOn(AudioAffect_Sound3D)) return;
		break;
	case AT_Streaming:
		if (!isOn(AudioAffect_Speech)) return;
		break;
	}

	AudioEventRTS event = *eventToPlay;
	event.generateFilename();
	event.generatePlayInfo();

	for (const auto& pair : m_adjustedVolumes)
	{
		if (pair.first == event.getEventName())
		{
			event.setVolume(pair.second);
			break;
		}
	}

	std::shared_ptr<MAAudioBuffer> buf = loadFileUncached(event.getFilename());
	if (!buf)
		return;

	MAPlayingAudio *playing = new MAPlayingAudio();
	playing->m_type = MA_PAT_Sample;
	if (!startSoundFromBuffer(playing, buf, FALSE, FALSE))
	{
		releasePlayingAudio(playing);
		return;
	}

	// Mission briefings use the speech volume slider.
	ma_sound_set_volume(playing->m_sound, event.getVolume() * getVolume(AudioAffect_Speech));
	m_forcePlayedSounds.push_back(playing);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::processRequestList()
{
	for (auto it = m_audioRequests.begin(); it != m_audioRequests.end(); )
	{
		AudioRequest *req = *it;
		if (!shouldProcessRequestThisFrame(req))
		{
			adjustRequest(req);
			++it;
			continue;
		}

		if (!req->m_requiresCheckForSample || checkForSample(req))
			processRequest(req);

		deleteInstance(req);
		it = m_audioRequests.erase(it);
	}
}

//-------------------------------------------------------------------------------------------------
Bool MiniaudioAudioManager::shouldProcessRequestThisFrame(AudioRequest *req) const
{
	if (!req->m_pendingEvent)
		return TRUE;
	return req->m_pendingEvent->getDelay() < MSEC_PER_LOGICFRAME_REAL;
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::adjustRequest(AudioRequest *req)
{
	if (!req->m_pendingEvent)
		return;
	req->m_pendingEvent->decrementDelay(MSEC_PER_LOGICFRAME_REAL);
	req->m_requiresCheckForSample = TRUE;
}

//-------------------------------------------------------------------------------------------------
Bool MiniaudioAudioManager::checkForSample(AudioRequest *req)
{
	if (!req->m_pendingEvent)
		return TRUE;

	if (!req->m_pendingEvent->getAudioEventInfo())
		getInfoForAudioEvent(req->m_pendingEvent.Peek());

	const AudioEventInfo *info = req->m_pendingEvent->getAudioEventInfo();
	if (!info || info->m_soundType != AT_SoundEffect)
		return TRUE;

	return m_sound ? m_sound->canPlayNow(req->m_pendingEvent.Peek()) : TRUE;
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::processRequest(AudioRequest *req)
{
	switch (req->m_request)
	{
	case AR_Play:
		playAudioEvent(req);
		break;
	case AR_Pause:
		pauseAudioEvent(req->m_handleToInteractOn);
		break;
	case AR_Stop:
		stopAudioEvent(req->m_handleToInteractOn);
		break;
	}
}

//-------------------------------------------------------------------------------------------------
std::shared_ptr<MAAudioBuffer> MiniaudioAudioManager::loadFileUncached(const AsciiString& filename) const
{
	if (filename.isEmpty())
		return nullptr;

	auto buf = std::make_shared<MAAudioBuffer>();
	buf->filename = filename;
	if (!readFileBytesFromVFS(filename, buf->bytes))
	{
		DEBUG_ASSERTLOG(filename.isEmpty(), ("MiniaudioAudioManager: Missing stream file '%s'", filename.str()));
		return nullptr;
	}
	return buf;
}

//-------------------------------------------------------------------------------------------------
Bool MiniaudioAudioManager::startSoundFromBuffer(MAPlayingAudio *playing, const std::shared_ptr<MAAudioBuffer>& buffer, Bool is3D, Bool isLooping)
{
	if (!m_engineInitialized || !m_state || !playing || !buffer || buffer->bytes.empty())
		return FALSE;

	ma_decoder *decoder = new ma_decoder();
	ma_decoder_config decCfg = ma_decoder_config_init_default();
	ma_result res = ma_decoder_init_memory(buffer->bytes.data(), buffer->bytes.size(), &decCfg, decoder);
	if (res != MA_SUCCESS)
	{
		delete decoder;
		return FALSE;
	}

	ma_sound *sound = new ma_sound();
	const ma_uint32 flags = is3D ? 0u : static_cast<ma_uint32>(MA_SOUND_FLAG_NO_SPATIALIZATION);
	res = ma_sound_init_from_data_source(&m_state->engine, reinterpret_cast<ma_data_source*>(decoder), flags, nullptr, sound);
	if (res != MA_SUCCESS)
	{
		delete sound;
		ma_decoder_uninit(decoder);
		delete decoder;
		return FALSE;
	}

	playing->m_buffer = buffer;
	playing->m_file = buffer.get();
	playing->m_decoder = decoder;
	playing->m_sound = sound;
	playing->m_isLoopingStream = isLooping;
	playing->m_lastCursorFrames = 0;
	playing->m_paused = FALSE;
	playing->m_ambientPaused = FALSE;

	ma_sound_set_looping(sound, isLooping ? MA_TRUE : MA_FALSE);

	if (is3D && playing->m_audioEventRTS)
	{
		// Use linear attenuation with rolloff=0 so miniaudio handles directional 3D panning
		// without double-attenuating on top of getEffectiveVolume()'s RTS range fade curve.
		ma_sound_set_spatialization_enabled(sound, MA_TRUE);
		ma_sound_set_positioning(sound, ma_positioning_absolute);
		ma_sound_set_attenuation_model(sound, ma_attenuation_model_linear);
		ma_sound_set_rolloff(sound, 0.0f);
		ma_sound_set_doppler_factor(sound, 0.0f);

		const AudioEventInfo *info = playing->m_audioEventRTS->getAudioEventInfo();
		const AudioSettings *settings = getAudioSettings();
		if (info && (info->m_type & ST_GLOBAL))
		{
			ma_sound_set_min_distance(sound, static_cast<float>(settings->m_globalMinRange));
			ma_sound_set_max_distance(sound, static_cast<float>(settings->m_globalMaxRange));
		}
		else if (info)
		{
			ma_sound_set_min_distance(sound, info->m_minDistance);
			ma_sound_set_max_distance(sound, info->m_maxDistance);
		}

		if (const Coord3D *pos = getCurrentPositionFromEvent(playing->m_audioEventRTS.Peek()))
			ma_sound_set_position(sound, pos->x, pos->y, pos->z);
	}

	if (playing->m_audioEventRTS)
	{
		const Real pitchShift = playing->m_audioEventRTS->getPitchShift();
		if (pitchShift > 0.0f)
			ma_sound_set_pitch(sound, pitchShift);

		ma_sound_set_volume(sound, getEffectiveVolume(playing->m_audioEventRTS.Peek()));
	}

	ma_sound_start(sound);
	return TRUE;
}

//-------------------------------------------------------------------------------------------------
Bool MiniaudioAudioManager::playPortion(MAPlayingAudio *playing)
{
	if (!playing || !playing->m_audioEventRTS)
		return FALSE;

	AudioEventRTS *event = playing->m_audioEventRTS.Peek();
	const AudioEventInfo *info = event->getAudioEventInfo();
	if (!info)
		return FALSE;

	const AsciiString filename = getPortionFilename(event);
	if (filename.isEmpty())
		return FALSE;

	const Bool isStream = (playing->m_type == MA_PAT_Stream);
	const Bool is3D = (playing->m_type == MA_PAT_3DSample);
	const Bool isLoopingMusic = (info->m_soundType == AT_Music);

	std::shared_ptr<MAAudioBuffer> buf;
	if (isStream)
		buf = loadFileUncached(filename);
	else
		buf = m_audioCache->load(filename, this);

	if (!buf)
		return FALSE;

	// Tear down previous sound/decoder before starting the next portion/loop.
	if (playing->m_sound)
	{
		ma_sound_stop(playing->m_sound);
		ma_sound_uninit(playing->m_sound);
		delete playing->m_sound;
		playing->m_sound = nullptr;
	}
	if (playing->m_decoder)
	{
		ma_decoder_uninit(playing->m_decoder);
		delete playing->m_decoder;
		playing->m_decoder = nullptr;
	}
	if (playing->m_buffer)
	{
		if (!isStream && m_audioCache)
			m_audioCache->release(playing->m_buffer);
		playing->m_buffer.reset();
		playing->m_file = nullptr;
	}

	if (!startSoundFromBuffer(playing, buf, is3D, isLoopingMusic))
	{
		if (!isStream && m_audioCache)
			m_audioCache->release(buf);
		return FALSE;
	}

	return TRUE;
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::playAudioEvent(AudioRequest *req)
{
	if (!m_engineInitialized || !m_state || !req || !req->m_pendingEvent)
		return;

	AudioEventRTS *event = req->m_pendingEvent.Peek();
	const AudioEventInfo *info = event->getAudioEventInfo();
	if (!info)
		return;

	const AudioHandle handleToKill = event->getHandleToKill();
	MAPlayingAudio *newPlaying = new MAPlayingAudio();
	newPlaying->m_audioEventRTS = req->m_pendingEvent;
	newPlaying->m_requestStop = req->m_requestStop;

	auto replaceHandle = [this, handleToKill](std::list<MAPlayingAudio*>& list) -> Bool
	{
		for (MAPlayingAudio *p : list)
		{
			if (p->m_audioEventRTS && p->m_audioEventRTS->getPlayingHandle() == handleToKill)
			{
				stopPlayingAudio(p);
				return TRUE;
			}
		}
		return FALSE;
	};

	switch (info->m_soundType)
	{
	case AT_Music:
	case AT_Streaming:
	{
		if (info->m_soundType == AT_Streaming && event->getUninterruptible())
			stopAllSpeech();

		Bool foundToReplace = FALSE;
		if (handleToKill)
			foundToReplace = replaceHandle(m_playingStreams);

		newPlaying->m_type = MA_PAT_Stream;
		if ((!handleToKill || foundToReplace) && playPortion(newPlaying))
		{
			if (info->m_soundType == AT_Streaming && event->getUninterruptible())
				setDisallowSpeech(TRUE);

			m_playingStreams.push_back(newPlaying);
			newPlaying = nullptr;
		}
		break;
	}

	case AT_SoundEffect:
	{
		if (event->isPositionalAudio())
		{
			Bool foundToReplace = FALSE;
			if (handleToKill)
				foundToReplace = replaceHandle(m_playing3DSounds);

			if (!handleToKill || foundToReplace)
			{
				if (getNumAvailable3DSamples() == 0)
					killLowestPrioritySoundImmediately(event);

				if (getNumAvailable3DSamples() > 0 || !handleToKill)
				{
					newPlaying->m_type = MA_PAT_3DSample;
					if (getCurrentPositionFromEvent(event) && playPortion(newPlaying))
					{
						m_playing3DSounds.push_back(newPlaying);
						newPlaying = nullptr;
					}
				}
			}
		}
		else
		{
			Bool foundToReplace = FALSE;
			if (handleToKill)
				foundToReplace = replaceHandle(m_playingSounds);

			if (!handleToKill || foundToReplace)
			{
				if (getNumAvailable2DSamples() == 0)
					killLowestPrioritySoundImmediately(event);

				if (getNumAvailable2DSamples() > 0 || !handleToKill)
				{
					newPlaying->m_type = MA_PAT_Sample;
					if (playPortion(newPlaying))
					{
						m_playingSounds.push_back(newPlaying);
						newPlaying = nullptr;
					}
				}
			}
		}
		break;
	}
	}

	if (newPlaying)
	{
		stopPlayingAudio(newPlaying);
		releasePlayingAudio(newPlaying);
	}
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::stopAudioEvent(AudioHandle handle)
{
	if (handle == AHSV_StopTheMusic || handle == AHSV_StopTheMusicFade)
	{
		for (MAPlayingAudio *playing : m_playingStreams)
		{
			if (!playing->m_audioEventRTS || !playing->m_audioEventRTS->getAudioEventInfo())
				continue;
			if (playing->m_audioEventRTS->getAudioEventInfo()->m_soundType == AT_Music)
			{
				if (handle == AHSV_StopTheMusicFade)
					fadePlayingAudio(playing);
				else
					stopPlayingAudio(playing);
			}
		}
		return;
	}

	for (auto it = m_audioRequests.begin(); it != m_audioRequests.end(); ++it)
	{
		AudioRequest *req = *it;
		if (req->m_pendingEvent && req->m_pendingEvent->getPlayingHandle() == handle)
		{
			const AudioEventInfo *info = req->m_pendingEvent->getAudioEventInfo();
			if (info && info->m_soundType == AT_SoundEffect)
			{
				req->m_requestStop = TRUE;
			}
			else
			{
				deleteInstance(req);
				m_audioRequests.erase(it);
			}
			return;
		}
	}

	for (MAPlayingAudio *playing : m_playingStreams)
	{
		if (playing->m_audioEventRTS && playing->m_audioEventRTS->getPlayingHandle() == handle)
		{
			stopPlayingAudio(playing);
			return;
		}
	}

	for (MAPlayingAudio *playing : m_playingSounds)
	{
		if (playing->m_audioEventRTS && playing->m_audioEventRTS->getPlayingHandle() == handle)
		{
			playing->m_requestStop = TRUE;
			return;
		}
	}

	for (MAPlayingAudio *playing : m_playing3DSounds)
	{
		if (playing->m_audioEventRTS && playing->m_audioEventRTS->getPlayingHandle() == handle)
		{
			playing->m_requestStop = TRUE;
			return;
		}
	}
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::pauseAudioEvent(AudioHandle handle)
{
	auto pauseInList = [handle](std::list<MAPlayingAudio*>& list) -> Bool
	{
		for (MAPlayingAudio *playing : list)
		{
			if (playing->m_audioEventRTS && playing->m_audioEventRTS->getPlayingHandle() == handle && playing->m_sound)
			{
				ma_sound_stop(playing->m_sound);
				playing->m_paused = TRUE;
				return TRUE;
			}
		}
		return FALSE;
	};

	if (pauseInList(m_playingSounds))   return;
	if (pauseInList(m_playing3DSounds)) return;
	pauseInList(m_playingStreams);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::stopPlayingAudio(MAPlayingAudio *playing)
{
	if (!playing || playing->m_status == MA_PS_Stopped)
		return;

	playing->m_status = MA_PS_Stopped;
	playing->m_rerequestOnNextUpdate = FALSE;

	if (playing->m_sound)
	{
		ma_sound_stop(playing->m_sound);
		ma_sound_uninit(playing->m_sound);
		delete playing->m_sound;
		playing->m_sound = nullptr;
	}

	if (playing->m_decoder)
	{
		ma_decoder_uninit(playing->m_decoder);
		delete playing->m_decoder;
		playing->m_decoder = nullptr;
	}

	if (playing->m_type == MA_PAT_Stream && playing->m_audioEventRTS)
	{
		const AudioEventInfo *info = playing->m_audioEventRTS->getAudioEventInfo();
		if (info && info->m_soundType == AT_Streaming && playing->m_audioEventRTS->getUninterruptible())
			setDisallowSpeech(FALSE);
	}
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::releasePlayingAudio(MAPlayingAudio *playing)
{
	if (!playing)
		return;

	if (playing->m_sound)
	{
		ma_sound_stop(playing->m_sound);
		ma_sound_uninit(playing->m_sound);
		delete playing->m_sound;
		playing->m_sound = nullptr;
	}
	if (playing->m_decoder)
	{
		ma_decoder_uninit(playing->m_decoder);
		delete playing->m_decoder;
		playing->m_decoder = nullptr;
	}
	if (playing->m_buffer)
	{
		if (playing->m_type != MA_PAT_Stream && m_audioCache)
			m_audioCache->release(playing->m_buffer);
		playing->m_buffer.reset();
		playing->m_file = nullptr;
	}

	delete playing;
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::releaseStoppedInList(std::list<MAPlayingAudio*>& list)
{
	for (auto it = list.begin(); it != list.end(); )
	{
		MAPlayingAudio *playing = *it;
		if (playing->m_status == MA_PS_Stopped)
		{
			releasePlayingAudio(playing);
			it = list.erase(it);
		}
		else
		{
			++it;
		}
	}
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::stopAllAudioImmediately()
{
	auto stopAll = [this](std::list<MAPlayingAudio*>& list)
	{
		for (MAPlayingAudio *playing : list)
			stopPlayingAudio(playing);
		releaseStoppedInList(list);
	};

	stopAll(m_playingSounds);
	stopAll(m_playing3DSounds);
	stopAll(m_playingStreams);
	stopAll(m_fadingAudio);
	stopAll(m_forcePlayedSounds);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::stopAllSpeech()
{
	for (MAPlayingAudio *playing : m_playingStreams)
	{
		const AudioEventInfo *info = playing->m_audioEventRTS ? playing->m_audioEventRTS->getAudioEventInfo() : nullptr;
		if (info && info->m_soundType == AT_Streaming)
			stopPlayingAudio(playing);
	}
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::fadePlayingAudio(MAPlayingAudio *playing)
{
	if (playing)
		playing->m_fade = TRUE;
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::adjustPlayingVolume(MAPlayingAudio *playing)
{
	if (!playing || !playing->m_sound || !playing->m_audioEventRTS)
		return;

	ma_sound_set_volume(playing->m_sound, getEffectiveVolume(playing->m_audioEventRTS.Peek()));
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::rerequestPlayingAudio(MAPlayingAudio *playing)
{
	AudioRequest *req = allocateAudioRequest();
	req->m_pendingEvent = playing->m_audioEventRTS;
	req->m_requiresCheckForSample = TRUE;
	req->m_requestStop = playing->m_requestStop;
	appendAudioRequest(req);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::rerequestPlayingAudioWhenSignalled(MAPlayingAudio *playing)
{
	if (playing->m_rerequestOnNextUpdate)
	{
		rerequestPlayingAudio(playing);
		playing->m_rerequestOnNextUpdate = FALSE;
	}
}

//-------------------------------------------------------------------------------------------------
Bool MiniaudioAudioManager::startNextLoop(MAPlayingAudio *playing)
{
	if (!playing || playing->m_status != MA_PS_Playing || playing->m_requestStop || !playing->m_audioEventRTS)
		return FALSE;

	if (!playing->m_audioEventRTS->hasMoreLoops())
		return FALSE;

	playing->m_audioEventRTS->generateFilename();
	if (playing->m_audioEventRTS->getDelay() > MSEC_PER_LOGICFRAME_REAL)
	{
		playing->m_rerequestOnNextUpdate = TRUE;
		playing->m_status = MA_PS_Stopping;
		return TRUE;
	}

	return playPortion(playing);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::handleSoundFinished(MAPlayingAudio *playing)
{
	if (!playing || !playing->m_audioEventRTS)
	{
		stopPlayingAudio(playing);
		return;
	}

	AudioEventRTS *event = playing->m_audioEventRTS.Peek();
	const AudioEventInfo *info = event->getAudioEventInfo();
	if (!info)
	{
		stopPlayingAudio(playing);
		return;
	}

	if (info->m_control & AC_LOOP)
	{
		if (event->getNextPlayPortion() == PP_Attack)
			event->setNextPlayPortion(PP_Sound);
		if (event->getNextPlayPortion() == PP_Sound)
		{
			event->decreaseLoopCount();
			if (startNextLoop(playing))
				return;
		}
	}

	event->advanceNextPlayPortion();
	if (playing->m_type != MA_PAT_Stream && event->getNextPlayPortion() != PP_Done)
	{
		if (playPortion(playing))
			return;
	}

	playing->m_status = MA_PS_Stopping;
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::processPlayingList()
{
	// 2D sounds
	for (MAPlayingAudio *playing : m_playingSounds)
	{
		if (playing->m_status == MA_PS_Playing && !playing->m_paused && !playing->m_ambientPaused && playing->m_sound)
		{
			if (ma_sound_at_end(playing->m_sound))
				handleSoundFinished(playing);
		}

		if (playing->m_status == MA_PS_Stopping)
		{
			rerequestPlayingAudioWhenSignalled(playing);
			stopPlayingAudio(playing);
			continue;
		}

		if (playing->m_status == MA_PS_Stopped)
			continue;

		if (m_volumeHasChanged)
			adjustPlayingVolume(playing);
	}

	// 3D positional sounds
	for (MAPlayingAudio *playing : m_playing3DSounds)
	{
		if (playing->m_status == MA_PS_Playing && !playing->m_paused && !playing->m_ambientPaused && playing->m_sound)
		{
			if (ma_sound_at_end(playing->m_sound))
				handleSoundFinished(playing);
		}

		if (playing->m_status == MA_PS_Stopping)
		{
			rerequestPlayingAudioWhenSignalled(playing);
			stopPlayingAudio(playing);
			continue;
		}

		if (playing->m_status == MA_PS_Stopped)
			continue;

		AudioEventRTS *event = playing->m_audioEventRTS.Peek();
		const Coord3D *pos = getCurrentPositionFromEvent(event);
		if (!pos || event->isDead())
		{
			stopPlayingAudio(playing);
			continue;
		}

		const Real effectiveVolume = getEffectiveVolume(event);
		const AudioEventInfo *info = event->getAudioEventInfo();
		Real volForConsideration = effectiveVolume / (m_sound3DVolume > 0.0f ? m_sound3DVolume : 1.0f);
		const Bool playAnyways = info && (BitIsSet(info->m_type, ST_GLOBAL) || info->m_priority == AP_CRITICAL);
		if (volForConsideration < m_audioSettings->m_minVolume && !playAnyways)
		{
			stopPlayingAudio(playing);
			continue;
		}

		if (playing->m_sound)
		{
			ma_sound_set_position(playing->m_sound, pos->x, pos->y, pos->z);
			ma_sound_set_volume(playing->m_sound, effectiveVolume);
		}
	}

	// Streaming music & speech
	for (MAPlayingAudio *playing : m_playingStreams)
	{
		if (playing->m_status == MA_PS_Playing && !playing->m_paused && playing->m_sound)
		{
			if (playing->m_isLoopingStream)
			{
				ma_uint64 cursor = 0;
				if (ma_sound_get_cursor_in_pcm_frames(playing->m_sound, &cursor) == MA_SUCCESS)
				{
					if (cursor < playing->m_lastCursorFrames)
						++playing->m_musicLoopCount;
					playing->m_lastCursorFrames = cursor;
				}
			}
			else if (ma_sound_at_end(playing->m_sound))
			{
				handleSoundFinished(playing);
			}
		}

		if (playing->m_status == MA_PS_Stopping)
		{
			rerequestPlayingAudioWhenSignalled(playing);
			stopPlayingAudio(playing);
			continue;
		}

		if (playing->m_status == MA_PS_Stopped)
			continue;

		if (m_volumeHasChanged)
			adjustPlayingVolume(playing);
	}

	releaseStoppedInList(m_playingSounds);
	releaseStoppedInList(m_playing3DSounds);
	releaseStoppedInList(m_playingStreams);

	// Move streams flagged for fade-out to m_fadingAudio.
	for (auto it = m_playingStreams.begin(); it != m_playingStreams.end(); )
	{
		MAPlayingAudio *playing = *it;
		if (playing->m_fade)
		{
			m_fadingAudio.push_back(playing);
			it = m_playingStreams.erase(it);
		}
		else
		{
			++it;
		}
	}

	if (m_volumeHasChanged)
	{
		m_volumeHasChanged = FALSE;
	}
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::processFadingList()
{
	const Int fadeFrames = std::max(1, getAudioSettings()->m_fadeAudioFrames);

	for (MAPlayingAudio *playing : m_fadingAudio)
	{
		if (playing->m_framesFaded >= fadeFrames)
		{
			stopPlayingAudio(playing);
			continue;
		}

		if (playing->m_status == MA_PS_Stopped)
			continue;

		++playing->m_framesFaded;
		Real volume = playing->m_audioEventRTS ? getEffectiveVolume(playing->m_audioEventRTS.Peek()) : 0.0f;
		volume *= (1.0f - static_cast<Real>(playing->m_framesFaded) / static_cast<Real>(fadeFrames));
		if (playing->m_sound)
			ma_sound_set_volume(playing->m_sound, std::max(0.0f, volume));
	}

	releaseStoppedInList(m_fadingAudio);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::updateForcePlayedList()
{
	for (MAPlayingAudio *playing : m_forcePlayedSounds)
	{
		if (playing->m_status == MA_PS_Playing && playing->m_sound && ma_sound_at_end(playing->m_sound))
			stopPlayingAudio(playing);
	}
	releaseStoppedInList(m_forcePlayedSounds);
}

//-------------------------------------------------------------------------------------------------
MAPlayingAudio *MiniaudioAudioManager::findActiveMusic(const AsciiString *trackName)
{
	for (MAPlayingAudio *playing : m_playingStreams)
	{
		if (playing->m_status != MA_PS_Playing || playing->m_fade || !playing->m_audioEventRTS)
			continue;
		const AudioEventInfo *info = playing->m_audioEventRTS->getAudioEventInfo();
		if (!info || info->m_soundType != AT_Music)
			continue;
		if (trackName && *trackName != playing->m_audioEventRTS->getEventName())
			continue;
		return playing;
	}
	return nullptr;
}

//-------------------------------------------------------------------------------------------------
const MAPlayingAudio *MiniaudioAudioManager::findActiveMusic(const AsciiString *trackName) const
{
	return const_cast<MiniaudioAudioManager*>(this)->findActiveMusic(trackName);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::setHardwareAccelerated(Bool accel)
{
	AudioManager::setHardwareAccelerated(accel);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::setSpeakerSurround(Bool surround)
{
	AudioManager::setSpeakerSurround(surround);
}

//-------------------------------------------------------------------------------------------------
Real MiniaudioAudioManager::computeFileLengthMS(const AsciiString& strToLoad) const
{
	if (strToLoad.isEmpty())
		return 0.0f;

	std::vector<char> bytes;
	if (!readFileBytesFromVFS(strToLoad, bytes))
		return 0.0f;

	ma_decoder decoder;
	ma_decoder_config decCfg = ma_decoder_config_init_default();
	if (ma_decoder_init_memory(bytes.data(), bytes.size(), &decCfg, &decoder) != MA_SUCCESS)
		return 0.0f;

	ma_uint64 frameCount = 0;
	Real lengthMS = 0.0f;
	if (ma_decoder_get_length_in_pcm_frames(&decoder, &frameCount) == MA_SUCCESS && decoder.outputSampleRate > 0)
	{
		lengthMS = static_cast<Real>((static_cast<double>(frameCount) * 1000.0) / static_cast<double>(decoder.outputSampleRate));
	}

	ma_decoder_uninit(&decoder);
	return lengthMS;
}

//-------------------------------------------------------------------------------------------------
Real MiniaudioAudioManager::getFileLengthMS(AsciiString strToLoad) const
{
	return computeFileLengthMS(strToLoad);
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::closeAnySamplesUsingFile(const void *fileToClose)
{
	if (!fileToClose)
		return;

	for (MAPlayingAudio *playing : m_playingSounds)
	{
		if (playing->m_file == fileToClose)
			stopPlayingAudio(playing);
	}
	for (MAPlayingAudio *playing : m_playing3DSounds)
	{
		if (playing->m_file == fileToClose)
			stopPlayingAudio(playing);
	}
}

//-------------------------------------------------------------------------------------------------
void MiniaudioAudioManager::setDeviceListenerPosition()
{
	if (!m_engineInitialized || !m_state)
		return;

	ma_engine_listener_set_position(&m_state->engine, 0, m_listenerPosition.x, m_listenerPosition.y, m_listenerPosition.z);
	ma_engine_listener_set_direction(&m_state->engine, 0, m_listenerOrientation.x, m_listenerOrientation.y, m_listenerOrientation.z);
	ma_engine_listener_set_world_up(&m_state->engine, 0, 0.0f, 0.0f, 1.0f);
}

//-------------------------------------------------------------------------------------------------
const Coord3D *MiniaudioAudioManager::getCurrentPositionFromEvent(AudioEventRTS *event) const
{
	if (!event || !event->isPositionalAudio())
		return nullptr;
	return event->getCurrentPosition();
}

//-------------------------------------------------------------------------------------------------
Real MiniaudioAudioManager::getEffectiveVolume(AudioEventRTS *event) const
{
	if (!event)
		return 0.0f;

	const AudioEventInfo *info = event->getAudioEventInfo();
	if (!info)
		return 0.0f;

	Real volume = event->getVolume() * event->getVolumeShift();

	switch (info->m_soundType)
	{
	case AT_Music:
		volume *= m_musicVolume;
		break;

	case AT_Streaming:
		volume *= m_speechVolume;
		break;

	case AT_SoundEffect:
		if (event->isPositionalAudio())
		{
			volume *= m_sound3DVolume;
			if (const Coord3D *pos = event->getCurrentPosition())
			{
				Coord3D distance = m_listenerPosition;
				distance.sub(*pos);

				const AudioSettings *settings = getAudioSettings();
				Real objMinDistance = info->m_minDistance;
				Real objMaxDistance = info->m_maxDistance;
				if (info->m_type & ST_GLOBAL)
				{
					objMinDistance = static_cast<Real>(settings->m_globalMinRange);
					objMaxDistance = static_cast<Real>(settings->m_globalMaxRange);
				}

				const Real objDistance = distance.length();
				if (objDistance >= objMaxDistance)
				{
					volume = 0.0f;
				}
				else if (settings->m_use3DSoundRangeVolumeFade && objDistance > objMinDistance)
				{
					Real attenuation = (objDistance - objMinDistance) / (objMaxDistance - objMinDistance);
					attenuation = std::pow(attenuation, settings->m_3DSoundRangeVolumeFadeExponent);
					volume *= (1.0f - attenuation);
				}
			}
		}
		else
		{
			volume *= m_soundVolume;
		}
		break;
	}

	return std::clamp(volume, 0.0f, 1.0f);
}

//-------------------------------------------------------------------------------------------------
// MiniaudioAudioManagerDummy
//-------------------------------------------------------------------------------------------------

void MiniaudioAudioManagerDummy::init()
{
	AudioManager::init();
	// Intentionally does NOT open any audio hardware device.
	// getFileLengthMS() still works accurately via in-memory ma_decoder.
}
