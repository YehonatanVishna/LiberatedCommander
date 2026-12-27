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

// FILE: MiniaudioAudioManager.h //////////////////////////////////////////////////////////////////
// Open-source audio backend powered by miniaudio (MIT-0 / Public Domain).
///////////////////////////////////////////////////////////////////////////////////////////////////

#pragma once

#include "Common/AsciiString.h"
#include "Common/GameAudio.h"
#include "WWLib/mutex.h"

#include <list>
#include <memory>
#include <vector>

class AudioEventRTS;
class DynamicAudioEventRTS;

struct MAAudioBuffer;
struct MAPlayingAudio;
class MAAudioFileCache;
struct MiniaudioEngineState;

enum MAPlayingAudioType CPP_11(: Int)
{
	MA_PAT_Sample,
	MA_PAT_3DSample,
	MA_PAT_Stream,
	MA_PAT_INVALID
};

enum MAPlayingStatus CPP_11(: Int)
{
	MA_PS_Playing,
	MA_PS_Stopping,
	MA_PS_Stopped
};

class MiniaudioAudioManager : public AudioManager
{
public:
#if defined(RTS_DEBUG)
	virtual void audioDebugDisplay(DebugDisplayInterface *dd, void *userData, FILE *fp = nullptr) override;
#endif

	MiniaudioAudioManager();
	virtual ~MiniaudioAudioManager() override;

	// SubsystemInterface / AudioManager lifecycle
	virtual void init() override;
	virtual void postProcessLoad() override;
	virtual void reset() override;
	virtual void update() override;

	// Device dependent stop, pause, resume
	virtual void stopAudio(AudioAffect which) override;
	virtual void pauseAudio(AudioAffect which) override;
	virtual void resumeAudio(AudioAffect which) override;
	virtual void pauseAmbient(Bool shouldPause) override;

	virtual void killAudioEventImmediately(AudioHandle audioEvent) override;
	virtual Bool isCurrentlyPlaying(AudioHandle handle) override;

	// Music tracks
	virtual AsciiString nextMusicTrack() override;
	virtual AsciiString prevMusicTrack() override;
	virtual Bool isMusicPlaying() const override;
	virtual Bool hasMusicTrackCompleted(const AsciiString& trackName, Int numberOfTimes) const override;

	// Device management
	virtual void openDevice() override;
	virtual void closeDevice() override;
	virtual void *getDevice() override;

	virtual void notifyOfAudioCompletion(UnsignedInt audioCompleted, UnsignedInt flags) override;

	// Providers & speakers
	virtual UnsignedInt getProviderCount() const override;
	virtual AsciiString getProviderName(UnsignedInt providerNum) const override;
	virtual UnsignedInt getProviderIndex(AsciiString providerName) const override;
	virtual void selectProvider(UnsignedInt providerNdx) override;
	virtual void unselectProvider() override;
	virtual UnsignedInt getSelectedProvider() const override;
	virtual void setSpeakerType(UnsignedInt speakerType) override;
	virtual UnsignedInt getSpeakerType() override;

	// Channel counts
	virtual UnsignedInt getNum2DSamples() const override;
	virtual UnsignedInt getNum3DSamples() const override;
	virtual UnsignedInt getNumStreams() const override;
	virtual UnsignedInt getNumAvailable2DSamples() const override;
	virtual UnsignedInt getNumAvailable3DSamples() const override;

	// Prioritization & limits
	virtual Bool doesViolateLimit(AudioEventRTS *event) const override;
	virtual Bool isPlayingLowerPriority(AudioEventRTS *event) const override;
	virtual Bool isPlayingAlready(AudioEventRTS *event) const override;
	virtual Bool isObjectPlayingVoice(UnsignedInt objID) const override;

	virtual void adjustVolumeOfPlayingAudio(AsciiString eventName, Real newVolume) override;
	virtual void removePlayingAudio(AsciiString eventName) override;
	virtual void removeAllDisabledAudio() override;

	// Bink integration (unused with open-source backend)
	virtual void *getHandleForBink() override;
	virtual void releaseHandleForBink() override;

	virtual void friend_forcePlayAudioEventRTS(const AudioEventRTS* eventToPlay) override;

	virtual void processRequestList() override;

	virtual void setHardwareAccelerated(Bool accel) override;
	virtual void setSpeakerSurround(Bool surround) override;

	virtual void setPreferredProvider(AsciiString providerNdx) override { m_pref3DProvider = providerNdx; }
	virtual void setPreferredSpeaker(AsciiString speakerType) override { m_prefSpeaker = speakerType; }

	virtual Real getFileLengthMS(AsciiString strToLoad) const override;
	virtual void closeAnySamplesUsingFile(const void *fileToClose) override;

protected:
	virtual void setDeviceListenerPosition() override;

	void processPlayingList();
	void processFadingList();
	void processRequest(AudioRequest *req);

	Bool shouldProcessRequestThisFrame(AudioRequest *req) const;
	void adjustRequest(AudioRequest *req);
	Bool checkForSample(AudioRequest *req);

	const Coord3D *getCurrentPositionFromEvent(AudioEventRTS *event) const;
	Real getEffectiveVolume(AudioEventRTS *event) const;

	void playAudioEvent(AudioRequest *req);
	void stopAudioEvent(AudioHandle handle);
	void pauseAudioEvent(AudioHandle handle);

	Bool startSoundFromBuffer(MAPlayingAudio *playing, const std::shared_ptr<MAAudioBuffer>& buffer, Bool is3D, Bool isLooping);
	Bool playPortion(MAPlayingAudio *playing);
	Bool startNextLoop(MAPlayingAudio *playing);
	void handleSoundFinished(MAPlayingAudio *playing);

	void stopPlayingAudio(MAPlayingAudio *playing);
	void releasePlayingAudio(MAPlayingAudio *playing);
	void releaseStoppedInList(std::list<MAPlayingAudio*>& list);
	void stopAllAudioImmediately();
	void stopAllSpeech();
	void fadePlayingAudio(MAPlayingAudio *playing);
	void adjustPlayingVolume(MAPlayingAudio *playing);
	void rerequestPlayingAudio(MAPlayingAudio *playing);
	void rerequestPlayingAudioWhenSignalled(MAPlayingAudio *playing);

	AudioEventRTS *findLowestPrioritySound(AudioEventRTS *event);
	Bool killLowestPrioritySoundImmediately(AudioEventRTS *event);

	MAPlayingAudio *findActiveMusic(const AsciiString *trackName = nullptr);
	const MAPlayingAudio *findActiveMusic(const AsciiString *trackName = nullptr) const;

	std::shared_ptr<MAAudioBuffer> loadFileUncached(const AsciiString& filename) const;
	void updateForcePlayedList();
	void stopAudioMatching(std::list<MAPlayingAudio*>& list, AudioAffect which, Bool isStreamList);
	void pauseOrResumeList(std::list<MAPlayingAudio*>& list, AudioAffect which, Bool isStreamList, Bool pause);

	Real computeFileLengthMS(const AsciiString& strToLoad) const;

protected:
	MiniaudioEngineState *m_state;
	MAAudioFileCache *m_audioCache;

	std::list<MAPlayingAudio*> m_playingSounds;
	std::list<MAPlayingAudio*> m_playing3DSounds;
	std::list<MAPlayingAudio*> m_playingStreams;
	std::list<MAPlayingAudio*> m_fadingAudio;
	std::list<MAPlayingAudio*> m_forcePlayedSounds;

	AsciiString m_pref3DProvider;
	AsciiString m_prefSpeaker;
	UnsignedInt m_selectedProvider;
	UnsignedInt m_selectedSpeakerType;

	UnsignedInt m_num2DSamples;
	UnsignedInt m_num3DSamples;
	UnsignedInt m_numStreams;

	Bool m_deviceOpened;
	Bool m_engineInitialized;
	Bool m_ambientPaused;
};

// Headless/dummy AudioManager that opens no audio device yet still reports accurate
// file lengths via miniaudio decoders for script timing and CRC consistency.
class MiniaudioAudioManagerDummy : public MiniaudioAudioManager
{
public:
#if defined(RTS_DEBUG)
	virtual void audioDebugDisplay(DebugDisplayInterface *dd, void *userData, FILE *fp = nullptr) override {}
#endif
	virtual void init() override;
	virtual void reset() override {}
	virtual void update() override {}
	virtual void stopAudio(AudioAffect which) override {}
	virtual void pauseAudio(AudioAffect which) override {}
	virtual void resumeAudio(AudioAffect which) override {}
	virtual void pauseAmbient(Bool shouldPause) override {}
	virtual void killAudioEventImmediately(AudioHandle audioEvent) override {}
	virtual Bool isCurrentlyPlaying(AudioHandle handle) override { return FALSE; }
	virtual AsciiString nextMusicTrack() override { return AsciiString::TheEmptyString; }
	virtual AsciiString prevMusicTrack() override { return AsciiString::TheEmptyString; }
	virtual Bool isMusicPlaying() const override { return FALSE; }
	virtual Bool hasMusicTrackCompleted(const AsciiString& trackName, Int numberOfTimes) const override { return FALSE; }
	virtual void openDevice() override {}
	virtual void closeDevice() override {}
	virtual void *getDevice() override { return nullptr; }
	virtual void notifyOfAudioCompletion(UnsignedInt audioCompleted, UnsignedInt flags) override {}
	virtual UnsignedInt getProviderCount() const override { return 0; }
	virtual AsciiString getProviderName(UnsignedInt providerNum) const override { return AsciiString::TheEmptyString; }
	virtual UnsignedInt getProviderIndex(AsciiString providerName) const override { return PROVIDER_ERROR; }
	virtual void selectProvider(UnsignedInt providerNdx) override {}
	virtual void unselectProvider() override {}
	virtual UnsignedInt getSelectedProvider() const override { return PROVIDER_ERROR; }
	virtual void setSpeakerType(UnsignedInt speakerType) override {}
	virtual UnsignedInt getSpeakerType() override { return 0; }
	virtual UnsignedInt getNum2DSamples() const override { return 0; }
	virtual UnsignedInt getNum3DSamples() const override { return 0; }
	virtual UnsignedInt getNumStreams() const override { return 0; }
	virtual UnsignedInt getNumAvailable2DSamples() const override { return 0; }
	virtual UnsignedInt getNumAvailable3DSamples() const override { return 0; }
	virtual Bool doesViolateLimit(AudioEventRTS *event) const override { return FALSE; }
	virtual Bool isPlayingLowerPriority(AudioEventRTS *event) const override { return FALSE; }
	virtual Bool isPlayingAlready(AudioEventRTS *event) const override { return FALSE; }
	virtual Bool isObjectPlayingVoice(UnsignedInt objID) const override { return FALSE; }
	virtual void adjustVolumeOfPlayingAudio(AsciiString eventName, Real newVolume) override {}
	virtual void removePlayingAudio(AsciiString eventName) override {}
	virtual void removeAllDisabledAudio() override {}
	virtual void *getHandleForBink() override { return nullptr; }
	virtual void releaseHandleForBink() override {}
	virtual void friend_forcePlayAudioEventRTS(const AudioEventRTS* eventToPlay) override {}
	virtual void processRequestList() override {}
	virtual void setPreferredProvider(AsciiString providerNdx) override {}
	virtual void setPreferredSpeaker(AsciiString speakerType) override {}
	virtual void closeAnySamplesUsingFile(const void *fileToClose) override {}
	virtual void setDeviceListenerPosition() override {}
};
