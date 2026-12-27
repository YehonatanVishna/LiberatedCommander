/*
**	LiberatedCommander
**	Copyright 2026 LiberatedCommander Project / TheSuperHackers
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

#include "PreRTS.h"
#include "GameClient/Intro.h"

#include "Common/FramePacer.h"

#include "GameClient/Display.h"
#include "GameClient/DisplayStringManager.h"
#include "GameClient/GameWindowManager.h"
#include "GameClient/GlobalLanguage.h"
#include "GameClient/Image.h"
#include <Utility/algorithm_adapter.h>


Intro::DisplayEntity::~DisplayEntity()
{
	if (displayString != nullptr && TheDisplayStringManager != nullptr)
	{
		TheDisplayStringManager->freeDisplayString(displayString);
	}
}

Intro::Intro()
	: m_currentState(IntroState_Start)
	, m_allowedStateFlags(0)
	, m_waitUntilMs(0)
	, m_fadeValue(0.0f)
{
	// Skip splash automatically under -quickstart / -nologo (which set m_playIntro = FALSE).
	if (TheGlobalData->m_playIntro)
	{
		m_allowedStateFlags |= 1u << IntroState_LiberatedCommanderSplash;
	}
}

void Intro::enterNextState()
{
	Int currentState = m_currentState;
	while (currentState < IntroState_Done)
	{
		++currentState;
		if (m_allowedStateFlags & (1u << currentState))
			break;
	}

	m_currentState = static_cast<IntroState>(currentState);
}

void Intro::update()
{
	if (m_waitUntilMs < timeGetTime())
	{
		enterNextState();

		switch (m_currentState)
		{
		case IntroState_LiberatedCommanderSplash: doLiberatedCommanderSplash(); break;
		case IntroState_Done: doPostIntro(); break;
		}
	}
}

void Intro::draw()
{
	switch (m_currentState)
	{
		case IntroState_LiberatedCommanderSplash: drawDisplayEntities(); break;
	}
}

Bool Intro::skipCurrentIntroStage()
{
	// Immediately skip the splash screen on click or keypress.
	Bool isSkipping = !isDone();
	m_waitUntilMs = 0;

	if (m_currentState == IntroState_LiberatedCommanderSplash)
	{
		enterNextState();
	}

	return isSkipping;
}

struct DisplaySetting
{
	DisplaySetting()
		: imageName(nullptr)
		, font("Arial")
		, text(nullptr)
		, centerOffsetY(0)
		, sizeX(10)
		, sizeY(10)
		, bold(false)
		, centered(false)
	{}

	const Char* imageName;
	const Char* font;
	const WideChar* text;
	Int centerOffsetY;
	Int sizeX;
	Int sizeY;
	Bool bold;
	Bool centered;
};

void Intro::doLiberatedCommanderSplash()
{
	std::vector<DisplaySetting> settings;

	const Real resolutionScale = GlobalLanguage::getResolutionFontSizeScale(GlobalLanguage::ResolutionFontSizeMethod_Strict);
	const Int screenWidth = TheDisplay->getWidth();
	Int centerOffsetY = -Int(90 * resolutionScale);

	if (TheMappedImageCollection != nullptr && TheMappedImageCollection->findImageByName("LiberatedCommanderLogo") != nullptr)
	{
		DisplaySetting setting;
		setting.imageName = "LiberatedCommanderLogo";
		setting.centerOffsetY = centerOffsetY;
		setting.sizeX = 160;
		setting.sizeY = 160;
		settings.push_back(setting);
		centerOffsetY += Int(176 * resolutionScale);
	}
	else
	{
		centerOffsetY += Int(48 * resolutionScale);
	}

	{
		DisplaySetting setting;
		setting.font = "Consolas";
		setting.text = L"LIBERATEDCOMMANDER";
		setting.sizeY = 36;
		setting.centerOffsetY = centerOffsetY;
		setting.bold = true;
		setting.centered = true;
		settings.push_back(setting);
		centerOffsetY += Int(56 * resolutionScale);
	}

	{
		DisplaySetting setting;
		setting.font = "Consolas";
		setting.text = L"Open-Source RTS \x2022 GPLv3 Engine by EA / TheSuperHackers \x2022 Clean-Room Original Assets";
		setting.sizeY = 14;
		setting.centerOffsetY = centerOffsetY;
		setting.bold = false;
		setting.centered = true;
		settings.push_back(setting);
	}

	m_displayEntities.clear();
	m_displayEntities.resize(settings.size());

	for (size_t i = 0; i < m_displayEntities.size(); ++i)
	{
		const DisplaySetting& s = settings[i];
		DisplayEntity& e = m_displayEntities[i];
		e.sizeX = Int(s.sizeX * resolutionScale);
		e.sizeY = Int(s.sizeY * resolutionScale);

		if (s.text != nullptr && TheDisplayStringManager != nullptr && TheFontLibrary != nullptr)
		{
			e.displayString = TheDisplayStringManager->newDisplayString();
			e.displayString->setText(s.text);
			e.displayString->setFont(TheFontLibrary->getFont(s.font, e.sizeY, s.bold));
			e.displayString->setWordWrap(screenWidth);
		}

		if (s.imageName != nullptr && TheMappedImageCollection != nullptr)
		{
			e.image = TheMappedImageCollection->findImageByName(s.imageName);
		}

		e.centerOffsetY = s.centerOffsetY;
	}

	doAsyncWait(2500);
	m_fadeValue = 0.0f;
}

void Intro::doPostIntro()
{
	TheWritableGlobalData->m_breakTheMovie = TRUE;
}

void Intro::doAsyncWait(UnsignedInt milliseconds)
{
	m_waitUntilMs = timeGetTime() + milliseconds;
}

void Intro::drawDisplayEntities()
{
	const Real alpha = 255.0f * std::clamp(m_fadeValue, 0.0f, 1.0f);
	const Color color = GameMakeColor(255, 255, 255, (Int)alpha);
	const Color dropColor = GameMakeColor(0, 0, 0, (Int)(alpha * 0.7f));
	const Int screenWidth = TheDisplay->getWidth();
	const Int screenHeight = TheDisplay->getHeight();

	TheDisplay->drawFillRect(0, 0, screenWidth, screenHeight, GameMakeColor(10, 14, 20, 255));

	for (size_t i = 0; i < m_displayEntities.size(); ++i)
	{
		DisplayEntity& e = m_displayEntities[i];

		if (e.displayString != nullptr)
		{
			ICoord2D pos;
			e.displayString->getSize(&pos.x, &pos.y);
			pos.x = (screenWidth / 2) - (pos.x / 2);
			pos.y = (screenHeight / 2) + e.centerOffsetY;
			e.displayString->draw(pos.x, pos.y, color, dropColor);
		}

		if (e.image != nullptr)
		{
			IRegion2D region;
			region.lo.x = (screenWidth / 2) - (e.sizeX / 2);
			region.hi.x = (screenWidth / 2) + (e.sizeX / 2);
			region.lo.y = (screenHeight / 2) + e.centerOffsetY;
			region.hi.y = region.lo.y + e.sizeY;
			TheDisplay->drawImage(e.image, region.lo.x, region.lo.y, region.hi.x, region.hi.y, color);
		}
	}

	constexpr const Real fadeInMs = 400.f;
	constexpr const Real fadeOutMs = 250.f;

	if (timeGetTime() + fadeOutMs > m_waitUntilMs)
	{
		if (m_fadeValue > 0.0f)
		{
			m_fadeValue -= TheFramePacer->getUpdateTime() * (1000.f / fadeOutMs);
			if (m_fadeValue < 0.0f)
				m_fadeValue = 0.0f;
		}
	}
	else if (m_fadeValue < 1.0f)
	{
		m_fadeValue += TheFramePacer->getUpdateTime() * (1000.f / fadeInMs);
		if (m_fadeValue > 1.0f)
			m_fadeValue = 1.0f;
	}
}
